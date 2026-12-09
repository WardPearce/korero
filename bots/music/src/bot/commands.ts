import type { Logger } from "../utils/logger.ts";
import { RateLimiter } from "../utils/limits.ts";
import { formatDuration, PlaybackError, trackInline, type MusicController } from "../queue/manager.ts";
import { bold, code, italic, link, mention, rich, type Content, type Inline } from "../utils/rich.ts";
import type { LoopMode, Requester } from "../queue/types.ts";
import { ExtractionError } from "../youtube/extractor.ts";
import { InputError, parsePlayInput, type PlayRequest } from "../youtube/input.ts";
import type { Authorizer } from "./permissions.ts";

export interface ParsedCommand {
  name: string;
  args: string;
}

const aliases: Record<string, string> = {
  p: "play", s: "skip", next: "skip", np: "nowplaying", now: "nowplaying", q: "queue", vol: "volume", v: "volume",
  dc: "leave", disconnect: "leave", rm: "remove", repeat: "loop", h: "help", commands: "help", unpause: "resume", connect: "join",
};

/** Splits a chat message into a command and its argument text, or returns null when it is not addressed to the bot. */
export function parseCommand(text: string, prefix: string): ParsedCommand | null {
  const trimmed = text.trim();
  if (!trimmed.startsWith(prefix) || trimmed.length > 2000) return null;
  const body = trimmed.slice(prefix.length);
  const match = body.match(/^([A-Za-z]+)(?:\s+([\s\S]*))?$/);
  if (!match) return null;
  const word = match[1]!.toLowerCase();
  const name = aliases[word] ?? word;
  return commands.has(name) ? { name, args: (match[2] ?? "").trim() } : null;
}

export interface CommandContext {
  args: string;
  requester: Requester;
  /** Answers the command. After `loading`, the first reply replaces the placeholder instead of posting anew. */
  reply(content: Content): void;
  /** Posts a placeholder straight away, for commands that take a while. */
  loading(content: Content): void;
  /** Replaces the command's latest message (posting one if there is none), for news that arrives later. */
  update(content: Content): void;
}

/** Where a command's answers go: the bot's channel. */
export interface Responder {
  /** Resolves to the posted message's ID, or null when it could not be posted. */
  send(content: Content): Promise<string | null>;
  /** Replaces a message the bot posted. Resolves to whether it worked. */
  edit(messageId: string, content: Content): Promise<boolean>;
}

export interface CommandServices {
  controller: MusicController;
  authorizer: Authorizer;
  prefix: string;
  maxQueryLength: number;
  extractionLimiter: RateLimiter;
  /** `wake` clears the bot's own AFK/deafen so a command finds it able to play. */
  voice: { join(): Promise<void>; leave(): Promise<void>; describe(): string; wake(): Promise<void> };
  logger: Logger;
}

interface CommandDefinition {
  usage: string;
  summary: string;
  /** Read-only commands are open to anyone who can chat in the bot's channel. */
  control: boolean;
  run(context: CommandContext, services: CommandServices): Promise<void> | void;
}

const pageSize = 10;
const loopModes: Record<string, LoopMode> = { off: "off", none: "off", track: "track", song: "track", one: "track", queue: "queue", all: "queue" };

/** The queue, one page at a time. Requesters are named, not mentioned, so listing the queue pings no one. */
function trackLines(services: CommandServices, page: number): Content {
  const { controller } = services;
  const { current, upcoming } = controller.queue;
  if (!current && !upcoming.length) return "The queue is empty.";
  const pages = Math.max(1, Math.ceil(upcoming.length / pageSize));
  const shown = Math.min(Math.max(1, page), pages);
  const lines: Inline[][] = [];
  if (current) lines.push([bold("Now:"), " ", ...trackInline(current.track), controller.paused ? " (paused)" : ""]);
  const start = (shown - 1) * pageSize;
  upcoming.slice(start, start + pageSize).forEach((entry, index) =>
    lines.push([bold(`${start + index + 1}.`), " ", ...trackInline(entry.track), " · ", italic(entry.requestedBy.displayName)]));
  const total = upcoming.reduce((sum, entry) => sum + (entry.track.durationSeconds ?? 0), 0);
  lines.push([`${upcoming.length} queued (${formatDuration(total)})` + (pages > 1 ? ` · page ${shown}/${pages}` : "") +
    (controller.loop !== "off" ? ` · loop ${controller.loop}` : "")]);
  return rich(...lines);
}

function lookingUp(request: PlayRequest): Inline[] {
  if (request.kind === "search") return ["🔎 Searching YouTube for ", bold(request.query), "…"];
  return [request.kind === "playlist" ? "🔎 Loading the playlist " : "🔎 Loading ", link(request.url, request.url), "…"];
}

const definitions: Record<string, CommandDefinition> = {
  play: {
    usage: "play <YouTube link or search>", summary: "Play now if idle, otherwise add to the queue", control: true,
    async run({ args, requester, reply, loading, update }, services) {
      if (!args) return reply(`Usage: ${services.prefix}play <YouTube link or search words>`);
      const request = parsePlayInput(args, services.maxQueryLength);
      const wait = services.extractionLimiter.take(requester.accountId);
      if (wait) return reply(`Slow down a little — try again in ${Math.ceil(wait / 1000)}s.`);
      // Looking a track up and joining voice take seconds; say so at once. The answer replaces this message.
      loading(rich(lookingUp(request)));
      // When the request starts playback, "Now playing" (or a failure) replaces this command's message as well.
      let extra: Inline[][] = [];
      let started = false;
      const result = await services.controller.enqueue(request, requester, {
        status: (line) => { started = true; update(rich(line, ...extra)); },
      });
      const notes: string[] = [];
      if (result.skipped.length) notes.push(`skipped ${result.skipped.length} (too long or live)`);
      if (result.overflow) notes.push(`${result.overflow} didn't fit in the queue`);
      const suffix = notes.length ? ` (${notes.join("; ")})` : "";
      const by = [" · requested by ", mention(requester)];
      const from: Inline[] = result.playlistTitle ? [" from ", bold(result.playlistTitle)] : [" from the playlist"];
      const [first] = result.added as [typeof result.added[number]];
      if (result.startsNow) {
        const more = result.added.length - 1;
        extra = more || suffix ? [[more ? `➕ ${more} more queued` : "", ...(more ? from : []), suffix]] : [];
        // Audio can, in principle, beat this reply; then "Now playing" is already showing.
        if (started) return;
        reply(result.added.length === 1
          ? rich(["🎶 Found ", ...trackInline(first.track), ", starting it now", ...by, suffix])
          : rich(["🎶 Loaded ", bold(`${result.added.length} tracks`), ...from, ", starting with ", ...trackInline(first.track), ...by, suffix]));
      } else if (result.added.length === 1) {
        reply(rich([`➕ Queued #${first.position}: `, ...trackInline(first.track), ...by, suffix]));
      } else {
        reply(rich(["➕ Queued ", bold(`${result.added.length} tracks`), ...from, ...by, suffix]));
      }
    },
  },
  skip: {
    usage: "skip", summary: "Skip the current track", control: true,
    run({ reply }, { controller }) {
      const skipped = controller.skip();
      reply(skipped ? rich(["⏭️ Skipped ", bold(skipped.track.title), "."]) : "Nothing is playing.");
    },
  },
  stop: {
    usage: "stop", summary: "Stop playback and clear the queue", control: true,
    run({ reply }, { controller }) {
      if (!controller.active && !controller.queue.length) return reply("Nothing is playing.");
      controller.stop();
      reply("Stopped and cleared the queue.");
    },
  },
  pause: {
    usage: "pause", summary: "Pause playback", control: true,
    run({ reply }, { controller }) {
      if (!controller.active) return reply("Nothing is playing.");
      reply(controller.pause() ? "Paused." : "Already paused.");
    },
  },
  resume: {
    usage: "resume", summary: "Resume playback", control: true,
    run({ reply }, { controller }) {
      if (!controller.active) return reply("Nothing is playing.");
      reply(controller.resume() ? "Resumed." : "Already playing.");
    },
  },
  queue: {
    usage: "queue [page]", summary: "Show the queue", control: false,
    run({ args, reply }, services) {
      const page = args ? Number.parseInt(args, 10) : 1;
      reply(trackLines(services, Number.isFinite(page) ? page : 1));
    },
  },
  nowplaying: {
    usage: "nowplaying", summary: "Show the current track and state", control: false,
    run({ reply }, { controller, voice }) {
      const entry = controller.queue.current;
      if (!entry) return reply(`Nothing is playing. ${voice.describe()}`);
      const { track } = entry;
      const position = formatDuration(controller.positionMs / 1000);
      const status = controller.paused ? "⏸️ Paused" : controller.state === "playing" ? "▶️ Playing" : `State: ${controller.state}`;
      reply(rich(
        [bold(`${status}:`), " ", ...trackInline(track)],
        [`${position} / ${formatDuration(track.durationSeconds)} · volume ${controller.volume} · loop ${controller.loop} · requested by `,
          italic(entry.requestedBy.displayName)],
        [link(track.url, track.url)],
        [voice.describe()],
      ));
    },
  },
  volume: {
    usage: "volume [0-100]", summary: "Show or set the volume", control: true,
    run({ args, reply }, { controller }) {
      if (!args) return reply(`Volume is ${controller.volume}.`);
      if (!/^\d{1,3}$/.test(args)) return reply("Volume must be a whole number from 0 to 100.");
      controller.setVolume(Number(args));
      reply(`Volume set to ${controller.volume}.`);
    },
  },
  shuffle: {
    usage: "shuffle", summary: "Shuffle the queued tracks", control: true,
    run({ reply }, { controller }) {
      const count = controller.shuffle();
      reply(count > 1 ? `Shuffled ${count} tracks.` : "There is nothing to shuffle.");
    },
  },
  loop: {
    usage: "loop <off|track|queue>", summary: "Repeat the current track or the whole queue", control: true,
    run({ args, reply }, { controller, prefix }) {
      const mode = loopModes[args.toLowerCase()];
      if (!mode) return reply(`Loop is ${controller.loop}. Usage: ${prefix}loop off | track | queue`);
      controller.setLoop(mode);
      reply(mode === "off" ? "Looping off." : mode === "track" ? "Repeating the current track." : "Repeating the queue.");
    },
  },
  remove: {
    usage: "remove <position>", summary: "Remove a queued track", control: true,
    run({ args, reply }, { controller, prefix }) {
      if (!/^\d{1,4}$/.test(args)) return reply(`Usage: ${prefix}remove <position> (see ${prefix}queue)`);
      const removed = controller.remove(Number(args));
      reply(removed ? rich(["🗑️ Removed ", bold(removed.track.title), "."]) : `There is no track at position ${args}.`);
    },
  },
  clear: {
    usage: "clear", summary: "Clear the queued tracks (keeps the current one)", control: true,
    run({ reply }, { controller }) {
      const count = controller.clear();
      reply(count ? `Cleared ${count} queued track${count === 1 ? "" : "s"}.` : "The queue is already empty.");
    },
  },
  join: {
    usage: "join", summary: "Rejoin voice in this channel", control: true,
    async run({ reply }, { voice }) {
      await voice.join();
      reply(`Joined. ${voice.describe()}`);
    },
  },
  leave: {
    usage: "leave", summary: "Stop, clear the queue and leave voice", control: true,
    async run({ reply }, { controller }) {
      await controller.leave();
      reply("Left the voice channel.");
    },
  },
  whoami: {
    usage: "whoami", summary: "Show your account ID (for the allow-list)", control: false,
    run({ requester, reply }, { authorizer }) {
      reply(`${requester.displayName}: ${requester.accountId}${authorizer.canControl(requester.accountId) ? " (can control playback)" : ""}`);
    },
  },
  help: {
    usage: "help", summary: "List commands", control: false,
    run({ requester, reply }, { prefix, authorizer }) {
      const canControl = authorizer.canControl(requester.accountId);
      const lines: Inline[][] = Object.values(definitions).filter((definition) => canControl || !definition.control)
        .map((definition) => [code(`${prefix}${definition.usage}`), ` — ${definition.summary}`]);
      if (!canControl) lines.push([`You can't control playback. Ask the bot's operator to allow your account (`, code(`${prefix}whoami`), ")."]);
      reply(rich(...lines));
    },
  },
};

const commands = new Map(Object.entries(definitions));

/** User-facing text for an error from a command; unexpected errors get a generic reply and a log entry. */
export function userMessage(error: unknown) {
  if (error instanceof InputError || error instanceof PlaybackError || error instanceof ExtractionError) return error.message;
  return null;
}

export class CommandRouter {
  private readonly services: CommandServices;
  private readonly spam: RateLimiter;
  private readonly warned = new Set<string>();

  constructor(services: CommandServices, spam = new RateLimiter(30, 60_000)) {
    this.services = services;
    this.spam = spam;
  }

  /**
   * Handles one chat message. Never throws: failures become replies. Resolves to whether it was a command, once its
   * replies are posted.
   */
  async handle(text: string, requester: Requester, respond: Responder) {
    const parsed = parseCommand(text, this.services.prefix);
    if (!parsed) return false;
    // The command's latest message, and whether the next reply replaces it (after `loading`) or follows it.
    let latest: Promise<string | null> | undefined;
    let replaceNext = false;
    const post = (content: Content, replace: boolean) => {
      const previous = replace ? latest : undefined;
      latest = previous
        ? previous.catch(() => null).then(async (id) => id !== null && await respond.edit(id, content) ? id : respond.send(content))
        : respond.send(content);
    };
    const context = {
      reply: (content: Content) => { post(content, replaceNext); replaceNext = false; },
      loading: (content: Content) => { post(content, false); replaceNext = true; },
      update: (content: Content) => post(content, true),
    };
    try {
      await this.dispatch(parsed, requester, context);
    } finally {
      await latest?.catch(() => {});
    }
    return true;
  }

  private async dispatch(parsed: ParsedCommand, requester: Requester, context: Pick<CommandContext, "reply" | "loading" | "update">) {
    const { reply } = context;
    const definition = definitions[parsed.name]!;
    const { logger, authorizer } = this.services;
    const wait = this.spam.take(requester.accountId);
    if (wait) {
      // Say so once per burst, then stay quiet so the limit also limits the bot's replies.
      if (!this.warned.has(requester.accountId)) {
        this.warned.add(requester.accountId);
        setTimeout(() => this.warned.delete(requester.accountId), wait).unref?.();
        reply(`${requester.displayName}, that's a lot of commands. I'll listen again in ${Math.ceil(wait / 1000)}s.`);
      }
      return;
    }
    if (definition.control && !authorizer.canControl(requester.accountId)) {
      logger.info("Refused a command from an account that is not allowed", { command: parsed.name, accountId: requester.accountId });
      reply(`Sorry ${requester.displayName}, you aren't allowed to control playback.`);
      return;
    }
    logger.info("Command", { command: parsed.name, accountId: requester.accountId });
    // Not awaited: playback waits for voice anyway, and the reply should not wait on a server round trip.
    void this.services.voice.wake();
    try {
      await definition.run({ args: parsed.args, requester, ...context }, this.services);
    } catch (error) {
      const message = userMessage(error);
      if (!message) logger.error("Command failed", { command: parsed.name, error });
      reply(message ?? "Something went wrong running that command. The bot's log has details.");
    }
  }
}
