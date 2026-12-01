import { expect, test } from "bun:test";
import { audioType, directMediaKind, mediaKind, mediaType, messageLinks, trimLink, youtubeVideo } from "../src/lib/chat/embeds";

test("previewable attachments are known image and video types, never SVG", () => {
  expect(mediaType("Photo.JPG")).toBe("image/jpeg");
  expect(mediaKind("clip.webm")).toBe("video");
  expect(mediaKind("party.gif")).toBe("image");
  expect(mediaKind("diagram.svg")).toBeUndefined();
  expect(mediaKind("notes.txt")).toBeUndefined();
  expect(mediaKind("archive")).toBeUndefined();
});

test("direct media links must be https and name a media file", () => {
  expect(directMediaKind("https://cdn.example/a/cat.png?size=large")).toBe("image");
  expect(directMediaKind("https://cdn.example/movie.mp4")).toBe("video");
  expect(directMediaKind("http://cdn.example/cat.png")).toBeUndefined();
  expect(directMediaKind("https://example.com/page")).toBeUndefined();
});

test("recognises YouTube watch, share, Shorts and embed links with start times", () => {
  expect(youtubeVideo("https://www.youtube.com/watch?v=dQw4w9WgXcQ")).toEqual({ id: "dQw4w9WgXcQ", start: 0 });
  expect(youtubeVideo("https://youtu.be/dQw4w9WgXcQ?t=1m30s")).toEqual({ id: "dQw4w9WgXcQ", start: 90 });
  expect(youtubeVideo("https://m.youtube.com/shorts/dQw4w9WgXcQ")).toEqual({ id: "dQw4w9WgXcQ", start: 0 });
  expect(youtubeVideo("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?start=42")).toEqual({ id: "dQw4w9WgXcQ", start: 42 });
  expect(youtubeVideo("https://www.youtube.com/watch?v=short")).toBeUndefined();
  expect(youtubeVideo("https://notyoutube.com/watch?v=dQw4w9WgXcQ")).toBeUndefined();
  expect(youtubeVideo("javascript:alert(1)")).toBeUndefined();
});

test("collects up to three distinct links from plain text, skipping inline code", () => {
  expect(trimLink("https://example.com/a).")).toBe("https://example.com/a");
  expect(trimLink("https://en.wikipedia.org/wiki/Foo_(bar)")).toBe("https://en.wikipedia.org/wiki/Foo_(bar)");
  expect(messageLinks("see https://example.com/a, www.example.org and `https://code.example/` then https://example.com/a"))
    .toEqual(["https://example.com/a", "https://www.example.org/"]);
  expect(messageLinks("https://a.example/ https://b.example/ https://c.example/ https://d.example/")).toHaveLength(3);
  expect(messageLinks("no links here")).toEqual([]);
});

test("audio attachments are recognised without becoming video", () => {
  expect(audioType("voice-memo.weba")).toBe("audio/webm");
  expect(audioType("memo.OGG")).toBe("audio/ogg");
  expect(audioType("memo.m4a")).toBe("audio/mp4");
  expect(audioType("song.mp3")).toBe("audio/mpeg");
  expect(audioType("clip.webm")).toBeUndefined();
  expect(mediaKind("voice-memo.weba")).toBeUndefined();
});
