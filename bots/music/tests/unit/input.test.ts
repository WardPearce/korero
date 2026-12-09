import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { InputError, parsePlayInput, parseYoutubeUrl, sanitizeQuery } from "../../src/youtube/input.ts";

const watch = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";

describe("YouTube URL validation", () => {
  for (const url of [
    "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
    "https://youtube.com/watch?v=dQw4w9WgXcQ&t=42s",
    "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
    "https://music.youtube.com/watch?v=dQw4w9WgXcQ&feature=share",
    "https://youtu.be/dQw4w9WgXcQ?si=abc",
    "https://www.youtube.com/shorts/dQw4w9WgXcQ",
    "https://www.youtube.com/live/dQw4w9WgXcQ",
    "https://www.youtube.com/embed/dQw4w9WgXcQ",
    "youtube.com/watch?v=dQw4w9WgXcQ",
    "http://youtu.be/dQw4w9WgXcQ",
  ]) {
    it(`accepts ${url}`, () => {
      assert.deepEqual(parseYoutubeUrl(url), { kind: "video", id: "dQw4w9WgXcQ", url: watch });
    });
  }

  it("queues the playlist a watch URL was opened from, starting at that video", () => {
    const playlist = { kind: "playlist", id: "PL123456789", url: "https://www.youtube.com/playlist?list=PL123456789", startId: "dQw4w9WgXcQ" };
    assert.deepEqual(parseYoutubeUrl("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL123456789&index=3"), playlist);
    assert.deepEqual(parseYoutubeUrl("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=PL123456789"), playlist);
    assert.deepEqual(parseYoutubeUrl("https://youtu.be/dQw4w9WgXcQ?list=PL123456789&si=x"), playlist);
  });

  it("keeps a watch URL from a mix, a private list or a malformed list as the single video", () => {
    for (const list of ["RDdQw4w9WgXcQ", "RDMMdQw4w9WgXcQ", "LL", "WL", "LM", "bad%20list"]) {
      assert.deepEqual(parseYoutubeUrl(`https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=${list}`), { kind: "video", id: "dQw4w9WgXcQ", url: watch }, list);
    }
  });

  it("recognises YouTube Music browse links to playlists", () => {
    assert.deepEqual(parseYoutubeUrl("https://music.youtube.com/browse/VLPL123456789"),
      { kind: "playlist", id: "PL123456789", url: "https://www.youtube.com/playlist?list=PL123456789" });
  });

  it("recognises playlist URLs and rebuilds them", () => {
    assert.deepEqual(parseYoutubeUrl("https://music.youtube.com/playlist?list=OLAK5uy_abc-DEF&si=x"),
      { kind: "playlist", id: "OLAK5uy_abc-DEF", url: "https://www.youtube.com/playlist?list=OLAK5uy_abc-DEF" });
  });

  for (const url of [
    "https://vimeo.com/123",
    "https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ",
    "https://evil.example/?u=youtube.com/watch?v=dQw4w9WgXcQ",
    "https://user:pass@youtube.com/watch?v=dQw4w9WgXcQ",
    "https://youtube.com:8080/watch?v=dQw4w9WgXcQ",
    "file:///etc/passwd",
    "ftp://youtube.com/watch?v=dQw4w9WgXcQ",
    "https://www.youtube.com/watch?v=short",
    "https://www.youtube.com/watch?v=dQw4w9WgXcQ%0A--exec",
    "https://www.youtube.com/channel/UC123",
    "https://www.youtube.com/playlist?list=bad%20list",
    "https://music.youtube.com/browse/MPREb_album",
    "https://music.youtube.com/browse/VL",
  ]) {
    it(`rejects ${url}`, () => {
      assert.throws(() => parseYoutubeUrl(url), InputError);
    });
  }
});

describe("play input", () => {
  it("turns words into a single-result search", () => {
    assert.deepEqual(parsePlayInput("  never   gonna\tgive ", 200), { kind: "search", query: "never gonna give", target: "ytsearch1:never gonna give" });
  });

  it("unwraps a link in angle brackets", () => {
    assert.equal(parsePlayInput("<https://youtu.be/dQw4w9WgXcQ>", 200).kind, "video");
  });

  it("does not treat a non-YouTube link as a search", () => {
    assert.throws(() => parsePlayInput("https://soundcloud.com/x/y", 200), /Only YouTube/);
  });

  it("keeps option-like words inside the search target", () => {
    const parsed = parsePlayInput("--exec rm -rf /", 200);
    assert.equal(parsed.kind === "search" && parsed.target, "ytsearch1:--exec rm -rf /");
  });

  it("strips control and bidi characters and enforces the length limit", () => {
    assert.equal(sanitizeQuery("a\u0000b‮c\nd", 50), "a b c d");
    assert.throws(() => sanitizeQuery("x".repeat(51), 50), /at most 50/);
    assert.throws(() => sanitizeQuery(" ​ ", 50), /Tell me what to play/);
  });
});
