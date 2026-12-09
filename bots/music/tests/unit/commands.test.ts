import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { CommandRouter, parseCommand, type CommandServices, type Responder } from "../../src/bot/commands.ts";
import type { RichMessage } from "../../src/utils/rich.ts";
import { Authorizer } from "../../src/bot/permissions.ts";
import { RateLimiter } from "../../src/utils/limits.ts";
import { silentLogger } from "../../src/utils/logger.ts";
import { controllerFixture, requester, track } from "./helpers.ts";

describe("parseCommand", () => {
  it("parses a command and its arguments", () => {
    assert.deepEqual(parseCommand("!play  never gonna give ", "!"), { name: "play", args: "never gonna give" });
    assert.deepEqual(parseCommand("!SKIP", "!"), { name: "skip", args: "" });
    assert.deepEqual(parseCommand("  !queue 2", "!"), { name: "queue", args: "2" });
  });

  it("resolves aliases", () => {
    assert.equal(parseCommand("!np", "!")?.name, "nowplaying");
    assert.equal(parseCommand("!q", "!")?.name, "queue");
    assert.equal(parseCommand("!vol 20", "!")?.name, "volume");
    assert.equal(parseCommand("!dc", "!")?.name, "leave");
  });

  it("supports multi-character prefixes", () => {
    assert.equal(parseCommand("m!play x", "m!")?.name, "play");
    assert.equal(parseCommand("!play x", "m!"), null);
  });

  it("ignores ordinary chat, unknown commands and a bare prefix", () => {
    for (const text of ["hello !play", "play song", "!", "!!", "!unknown", "! play", "!play-now", "!123"]) {
      assert.equal(parseCommand(text, "!"), null, text);
    }
  });
});

describe("Authorizer", () => {
  const id = "AAAAAAAA-1111-4111-8111-111111111111";
  it("allows listed accounts case-insensitively", () => {
    const authorizer = new Authorizer(new Set([id]), false);
    assert.equal(authorizer.canControl(id.toLowerCase()), true);
    assert.equal(authorizer.canControl("bbbbbbbb-1111-4111-8111-111111111111"), false);
  });

  it("denies everyone by default and allows everyone only when opted in", () => {
    assert.equal(new Authorizer(new Set(), false).canControl(id), false);
    assert.equal(new Authorizer(new Set(), true).canControl(id), true);
    assert.match(new Authorizer(new Set(), false).describe(), /no one may control playback/);
  });
});

function router(options: { allowed?: string[]; everyone?: boolean; spam?: RateLimiter; extraction?: RateLimiter; editFails?: boolean } = {}) {
  const fixture = controllerFixture();
  const voice = { joined: 0, async join() { this.joined++; }, async leave() {}, describe: () => "In Lobby.", woken: 0, async wake() { this.woken++; } };
  const services: CommandServices = {
    controller: fixture.controller, authorizer: new Authorizer(new Set(options.allowed ?? [requester.accountId]), options.everyone ?? false),
    prefix: "!", maxQueryLength: 100, extractionLimiter: options.extraction ?? new RateLimiter(100, 60_000), voice, logger: silentLogger,
  };
  /** Messages as posted, by ID; `edits` keeps every version so tests can see what was replaced. */
  const posted: RichMessage[] = [];
  const edits: { id: number; from: string; to: string }[] = [];
  const replies: string[] = [];
  const respond: Responder = {
    async send(content) {
      const message = typeof content === "string" ? { text: content } : content;
      posted.push(message);
      replies.push(message.text);
      return String(posted.length - 1);
    },
    async edit(id, content) {
      if (options.editFails) return false;
      const message = typeof content === "string" ? { text: content } : content;
      edits.push({ id: Number(id), from: posted[Number(id)]!.text, to: message.text });
      posted[Number(id)] = message;
      replies[Number(id)] = message.text;
      return true;
    },
  };
  const commands = new CommandRouter(services, options.spam);
  const send = async (text: string, who = requester) => {
    await commands.handle(text, who, respond);
    return replies.at(-1);
  };
  return { ...fixture, send, replies, posted, edits, voice };
}

describe("CommandRouter", () => {
  const stranger = { accountId: "22222222-2222-4222-8222-222222222222", displayName: "Bo" };

  it("refuses control commands from accounts not on the allow-list but answers read-only ones", async () => {
    const { send, player } = router();
    assert.match((await send("!play anything", stranger))!, /aren't allowed to control playback/);
    assert.match((await send("!stop", stranger))!, /aren't allowed/);
    assert.equal(await send("!queue", stranger), "The queue is empty.");
    assert.match((await send("!whoami", stranger))!, /22222222-2222-4222-8222-222222222222$/);
    const help = (await send("!help", stranger))!;
    assert.doesNotMatch(help, /!skip/);
    assert.match(help, /You can't control playback/);
    assert.deepEqual(player.calls, []);
  });

  it("wakes the bot for any command it accepts, but not for chatter, refusals or spam", async () => {
    const { send, voice } = router({ spam: new RateLimiter(2, 60_000) });
    await send("hello there");
    await send("!play anything", stranger);
    assert.equal(voice.woken, 0);
    await send("!queue");
    await send("!queue", stranger);
    assert.equal(voice.woken, 2);
    await send("!queue");
    assert.equal(voice.woken, 3);
    await send("!queue");
    assert.equal(voice.woken, 3, "rate-limited commands are dropped before waking");
  });

  it("plays and queues with feedback", async () => {
    const { send, extractor, player, edits } = router();
    extractor.tracks.set("first song", track("first song"));
    extractor.tracks.set("second song", track("second song", 65));
    assert.equal(await send("!play first song"), "🎶 Found first song — uploaded by Uploader [3:00], starting it now · requested by @Ana");
    assert.equal(player.playing?.track.title, "first song");
    assert.equal(await send("!play second song"), "➕ Queued #1: second song — uploaded by Uploader [1:05] · requested by @Ana");
    assert.deepEqual(edits.map(({ from }) => from), ["🔎 Searching YouTube for first song…", "🔎 Searching YouTube for second song…"],
      "each request is acknowledged at once, then the acknowledgement becomes the answer");
    assert.match((await send("!queue"))!, /^Now: first song[\s\S]*1\. second song[\s\S]*1 queued \(1:05\)$/);
  });

  it("edits one message from looking up to now playing", async () => {
    const { send, extractor, player, replies, edits } = router();
    extractor.tracks.set("song", track("song"));
    await send("!play song");
    player.emit("started");
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(replies, ["▶️ Now playing: song — uploaded by Uploader [3:00] · requested by @Ana"]);
    assert.deepEqual(edits.map(({ from }) => from), ["🔎 Searching YouTube for song…", "🎶 Found song — uploaded by Uploader [3:00], starting it now · requested by @Ana"]);
  });

  it("loads a playlist into the same message and says how many more are queued", async () => {
    const { send, extractor, player, replies } = router();
    extractor.playlistTracks = [track("a"), track("b"), track("c")];
    assert.equal(await send("!play https://www.youtube.com/watch?v=bxxxxxxxxxx&list=PLabcdef"),
      "🎶 Loaded 2 tracks from Mixtape, starting with b — uploaded by Uploader [3:00] · requested by @Ana");
    player.emit("started");
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(replies, ["▶️ Now playing: b — uploaded by Uploader [3:00] · requested by @Ana\n➕ 1 more queued from Mixtape"]);
    assert.equal(await send("!play https://www.youtube.com/playlist?list=PLabcdef"), "➕ Queued 3 tracks from Mixtape · requested by @Ana");
  });

  it("acknowledges a request before looking it up", async () => {
    const { send, extractor, replies } = router();
    let release!: () => void;
    const gate = new Promise<void>((resolve) => { release = resolve; });
    const resolve = extractor.resolve.bind(extractor);
    extractor.resolve = async (request) => { await gate; return resolve(request); };
    extractor.tracks.set("slow song", track("slow song"));
    const done = send("!play slow song");
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(replies, ["🔎 Searching YouTube for slow song…"]);
    release();
    await done;
    assert.equal(replies.length, 1, "the answer replaces the placeholder");
    assert.match(replies[0]!, /^🎶 Found slow song/);
  });

  it("mentions the requester with rich formatting that matches the plain text", async () => {
    const { send, extractor, posted } = router();
    extractor.tracks.set("a <b> & c", track("a <b> & c", 60, { artist: "Band" }));
    await send("!play a <b> & c");
    const message = posted.at(-1)!;
    assert.deepEqual(message.mentions, { accounts: [requester.accountId] });
    assert.match(message.html!, new RegExp(`<span data-mention="account:${requester.accountId}">@Ana</span>`));
    assert.match(message.html!, /<a href="https:\/\/www\.youtube\.com\/watch\?v=[^"]+"><strong>a &lt;b&gt; &amp; c<\/strong><\/a>/);
    const visible = message.html!.replace(/<br>/g, "\n").replace(/<[^>]+>/g, "")
      .replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&amp;/g, "&");
    assert.equal(visible, message.text, "the server drops markup whose visible text differs");
  });

  it("replaces the placeholder with the error when a lookup fails", async () => {
    const { send, extractor, replies } = router();
    extractor.failure = new Error("boom");
    await send("!play nothing");
    assert.equal(replies.length, 1);
    assert.match(replies[0]!, /Something went wrong/);
  });

  it("posts the answer anew when the placeholder cannot be edited", async () => {
    const { send, extractor, replies } = router({ editFails: true });
    extractor.tracks.set("x", track("x"));
    await send("!play x");
    assert.equal(replies.length, 2);
    assert.match(replies[1]!, /^🎶 Found x/);
  });

  it("explains bad input instead of failing", async () => {
    const { send } = router();
    assert.match((await send("!play"))!, /Usage: !play/);
    assert.match((await send("!play https://example.com/video"))!, /Only YouTube/);
    assert.match((await send("!volume loud"))!, /whole number from 0 to 100/);
    assert.match((await send("!volume 150"))!, /0 to 100/);
    assert.match((await send("!remove x"))!, /Usage: !remove/);
    assert.match((await send("!remove 3"))!, /no track at position 3/);
    assert.match((await send("!loop sideways"))!, /Usage: !loop off \| track \| queue/);
  });

  it("reports nothing playing", async () => {
    const { send } = router();
    for (const command of ["!skip", "!pause", "!resume", "!stop"]) assert.equal(await send(command), "Nothing is playing.");
    assert.match((await send("!nowplaying"))!, /^Nothing is playing\. In Lobby\.$/);
  });

  it("sets volume and loop mode", async () => {
    const { send, controller } = router();
    assert.equal(await send("!volume 0"), "Volume set to 0.");
    assert.equal(await send("!volume 100"), "Volume set to 100.");
    assert.equal(await send("!volume"), "Volume is 100.");
    assert.equal(await send("!loop track"), "Repeating the current track.");
    assert.equal(controller.loop, "track");
    assert.equal(await send("!loop queue"), "Repeating the queue.");
    assert.equal(await send("!loop off"), "Looping off.");
  });

  it("rate-limits extraction per account", async () => {
    const { send, extractor } = router({ extraction: new RateLimiter(1, 60_000) });
    extractor.tracks.set("a", track("a"));
    await send("!play a");
    assert.match((await send("!play a"))!, /Slow down/);
    assert.equal(extractor.requests.length, 1);
  });

  it("warns once when an account floods commands, then stays quiet", async () => {
    const { send, replies } = router({ spam: new RateLimiter(2, 60_000) });
    await send("!queue");
    await send("!queue");
    await send("!queue");
    await send("!queue");
    assert.equal(replies.filter((text) => /a lot of commands/.test(text)).length, 1);
    assert.equal(replies.length, 3);
  });

  it("turns unexpected errors into a generic reply", async () => {
    const { send, extractor } = router();
    extractor.failure = new Error("/srv/secret/path exploded");
    const reply = (await send("!play boom"))!;
    assert.match(reply, /Something went wrong/);
    assert.doesNotMatch(reply, /secret/);
  });
});
