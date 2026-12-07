import type { Logger } from "../utils/logger.ts";
import { RateLimiter } from "../utils/limits.ts";
import { describeTrack, formatDuration, PlaybackError, type MusicController } from "../queue/manager.ts";
import type { LoopMode, Requester } from "../queue/types.ts";
import { ExtractionError } from "../youtube/extractor.ts";
import { InputError, parsePlayInput } from "../youtube/input.ts";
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
  reply(text: string): void;
}

export interface CommandServices {
  controller: MusicController;
  authorizer: Authorizer;
  prefix: string;
  maxQueryLength: number;
  extractionLimiter: RateLimiter;
  voice: { join(): Promise<void>; leave(): Promise<void>; describe(): string };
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

function trackLines(services: CommandServices, page: number) {
  const { controller } = services;
  const { current, upcoming } = controller.queue;
  if (!current && !upcoming.length) return "The queue is empty.";
  const pages = Math.max(1, Math.ceil(upcoming.length / pageSize));
  const shown = Math.min(Math.max(1, page), pages);
  const lines: string[] = [];
  if (current) lines.push(`Now: ${describeTrack(current.track)}${controller.paused ? " (paused)" : ""}`);
  const start = (shown - 1) * pageSize;
  upcoming.slice(start, start + pageSize).forEach((entry, index) =>
    lines.push(`${start + index + 1}. ${describeTrack(entry.track)} · ${entry.requestedBy.displayName}`));
  const total = upcoming.reduce((sum, entry) => sum + (entry.track.durationSeconds ?? 0), 0);
  lines.push(`${upcoming.length} queued (${formatDuration(total)})` + (pages > 1 ? ` · page ${shown}/${pages}` : "") +
    (controller.loop !== "off" ? ` · loop ${controller.loop}` : ""));
  return lines.join("\n");
}

const definitions: Record<string, CommandDefinition> = {
  play: {
    usage: "play <YouTube link or search>", summary: "Play now if idle, otherwise add to the queue", control: true,
    async run({ args, requester, reply }, services) {
      if (!args) return reply(`Usage: ${services.prefix}play <YouTube link or search words>`);
      const request = parsePlayInput(args, services.maxQueryLength);
      const wait = services.extractionLimiter.take(requester.accountId);
      if (wait) return reply(`Slow down a little — try again in ${Math.ceil(wait / 1000)}s.`);
      const result = await services.controller.enqueue(request, requester);
      const notes: string[] = [];
      if (result.skipped.length) notes.push(`skipped ${result.skipped.length} (too long or live)`);
      if (result.overflow) notes.push(`${result.overflow} didn't fit in the queue`);
      const suffix = notes.length ? ` (${notes.join("; ")})` : "";
      if (result.added.length === 1) {
        const [{ track, position }] = result.added as [typeof result.added[number]];
        // "Now playing" is announced by the controller when playback starts.
        if (!result.startsNow) reply(`Queued #${position}: ${describeTrack(track)}${suffix}`);
        else if (suffix) reply(suffix.trim());
      } else {
        reply(`Queued ${result.added.length} tracks from the playlist${suffix}.`);
      }
    },
  },
  skip: {
    usage: "skip", summary: "Skip the current track", control: true,
    run({ reply }, { controller }) {
      const skipped = controller.skip();
      reply(skipped ? `Skipped ${skipped.track.title}.` : "Nothing is playing.");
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
      reply([
        `${controller.paused ? "Paused" : controller.state === "playing" ? "Playing" : `State: ${controller.state}`}: ${describeTrack(track)}`,
        `${position} / ${formatDuration(track.durationSeconds)} · volume ${controller.volume} · loop ${controller.loop} · requested by ${entry.requestedBy.displayName}`,
        track.url,
        voice.describe(),
      ].filter(Boolean).join("\n"));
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
      reply(removed ? `Removed ${removed.track.title}.` : `There is no track at position ${args}.`);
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
      const lines = Object.values(definitions).filter((definition) => canControl || !definition.control)
        .map((definition) => `${prefix}${definition.usage} — ${definition.summary}`);
      if (!canControl) lines.push(`You can't control playback. Ask the bot's operator to allow your account (${prefix}whoami).`);
      reply(lines.join("\n"));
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

  /** Handles one chat message. Never throws: failures become replies. Returns whether it was a command. */
  async handle(text: string, requester: Requester, reply: (text: string) => void) {
    const parsed = parseCommand(text, this.services.prefix);
    if (!parsed) return false;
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
      return true;
    }
    if (definition.control && !authorizer.canControl(requester.accountId)) {
      logger.info("Refused a command from an account that is not allowed", { command: parsed.name, accountId: requester.accountId });
      reply(`Sorry ${requester.displayName}, you aren't allowed to control playback.`);
      return true;
    }
    logger.info("Command", { command: parsed.name, accountId: requester.accountId });
    try {
      await definition.run({ args: parsed.args, requester, reply }, this.services);
    } catch (error) {
      const message = userMessage(error);
      if (!message) logger.error("Command failed", { command: parsed.name, error });
      reply(message ?? "Something went wrong running that command. The bot's log has details.");
    }
    return true;
  }
}
