import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { CommandRouter, parseCommand, type CommandServices } from "../../src/bot/commands.ts";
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

function router(options: { allowed?: string[]; everyone?: boolean; spam?: RateLimiter; extraction?: RateLimiter } = {}) {
  const fixture = controllerFixture();
  const voice = { joined: 0, async join() { this.joined++; }, async leave() {}, describe: () => "In Lobby." };
  const services: CommandServices = {
    controller: fixture.controller, authorizer: new Authorizer(new Set(options.allowed ?? [requester.accountId]), options.everyone ?? false),
    prefix: "!", maxQueryLength: 100, extractionLimiter: options.extraction ?? new RateLimiter(100, 60_000), voice, logger: silentLogger,
  };
  const replies: string[] = [];
  const commands = new CommandRouter(services, options.spam);
  const send = async (text: string, who = requester) => {
    await commands.handle(text, who, (reply) => replies.push(reply));
    return replies.at(-1);
  };
  return { ...fixture, send, replies, voice };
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

  it("plays and queues with feedback", async () => {
    const { send, extractor, player } = router();
    extractor.tracks.set("first song", track("first song"));
    extractor.tracks.set("second song", track("second song", 65));
    assert.equal(await send("!play first song"), undefined, "the controller announces now playing itself");
    assert.equal(player.playing?.track.title, "first song");
    assert.equal(await send("!play second song"), "Queued #1: second song — uploaded by Uploader [1:05]");
    assert.match((await send("!queue"))!, /^Now: first song[\s\S]*1\. second song[\s\S]*1 queued \(1:05\)$/);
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
