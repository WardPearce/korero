#!/usr/bin/env node
// A stand-in for yt-dlp used by tests. It understands the arguments the bot passes and serves sine tones, so tests
// exercise the real process pipeline without contacting YouTube.
//
// Video IDs (11 characters):
//   tone440AAAA / tone660AAAA / tone880AAAA  a tone at that frequency, FAKE_DURATION seconds long (default 20)
//   goneAAAAAAA                               "Video unavailable"
//   longAAAAAAA                               metadata says 5 hours
//   failAAAAAAA                               streaming exits with an error after starting
// Searches ("ytsearch1:<words>") return tone440AAAA unless the words contain "nothing".
import { spawn } from "node:child_process";

const args = process.argv.slice(2);
if (args.includes("--version")) {
  process.stdout.write("2099.01.01-fake\n");
  process.exit(0);
}
const target = args[args.indexOf("--") + 1] ?? args.at(-1);
const duration = Number(process.env.FAKE_DURATION ?? 20);

function videoId(value) {
  if (value.startsWith("ytsearch1:")) return value.includes("nothing") ? null : "tone440AAAA";
  return new URL(value).searchParams.get("v");
}

function info(id) {
  return {
    _type: "video", id, title: `Test tone ${id.slice(4, 7)}`, channel: "Tone Generator - Topic", uploader: "Tone Generator - Topic",
    duration: id === "longAAAAAAA" ? 18_000 : duration, thumbnail: `https://i.ytimg.com/vi/${id}/hqdefault.jpg`,
    webpage_url: `https://www.youtube.com/watch?v=${id}`, live_status: "not_live", is_live: false,
    format_id: "251", acodec: "opus", vcodec: "none", abr: 128, protocol: "https",
    url: `https://rr1---sn-test.googlevideo.com/videoplayback?expire=9999999999&sig=SECRET`,
    http_headers: { "User-Agent": "test" },
  };
}

if (args.includes("-J")) {
  if (args.includes("--flat-playlist")) {
    const entries = ["tone440AAAA", "goneAAAAAAA", "tone660AAAA", "tone880AAAA"].map((id) => ({ _type: "url", ie_key: "Youtube", id,
      url: `https://www.youtube.com/watch?v=${id}`, title: `Listed ${id}`, duration, channel: "Lister" }));
    const range = args[args.indexOf("--playlist-items") + 1] ?? "1:100";
    const end = Number(range.split(":")[1] ?? 100);
    process.stdout.write(JSON.stringify({ _type: "playlist", id: "PLtest", title: "Test playlist", entries: entries.slice(0, end) }));
    process.exit(0);
  }
  const id = videoId(target);
  if (target.startsWith("ytsearch1:")) {
    process.stdout.write(JSON.stringify({ _type: "playlist", id: target, entries: id ? [info(id)] : [] }));
    process.exit(0);
  }
  if (id === "goneAAAAAAA") {
    process.stderr.write(`ERROR: [youtube] ${id}: Video unavailable. This video has been removed by the uploader\n`);
    process.exit(1);
  }
  process.stdout.write(JSON.stringify(info(id)));
  process.exit(0);
}

if (args.includes("-o")) {
  const id = videoId(target);
  if (id === "goneAAAAAAA") {
    process.stderr.write(`ERROR: [youtube] ${id}: Video unavailable\n`);
    process.exit(1);
  }
  const frequency = Number(id.slice(4, 7)) || 440;
  const seconds = id === "failAAAAAAA" ? 2 : duration;
  const ffmpeg = spawn(process.env.FFMPEG_BIN ?? "ffmpeg", ["-hide_banner", "-loglevel", "error", "-re", "-f", "lavfi", "-i",
    `sine=frequency=${frequency}:sample_rate=48000:duration=${seconds}`, "-af", "volume=4", "-c:a", "libopus", "-f", "webm", "pipe:1"],
    { stdio: ["ignore", "inherit", "inherit"] });
  const stop = () => ffmpeg.kill("SIGTERM");
  process.on("SIGTERM", () => { stop(); process.exit(143); });
  ffmpeg.on("exit", (code) => {
    if (id === "failAAAAAAA") {
      process.stderr.write("ERROR: unable to download video data: HTTP Error 403: Forbidden\n");
      process.exit(1);
    }
    process.exit(code ?? 1);
  });
} else {
  process.stderr.write(`fake yt-dlp: unsupported arguments ${args.join(" ")}\n`);
  process.exit(2);
}
