#!/usr/bin/env node
/**
 * Records the spoken sound clips the app plays by default: every `speech.events.<sound>` line in en.json, read by
 * Kokoro's Heart voice at normal speed. Run after changing an event line:
 *
 *   node scripts/generate-speech-clips.mjs            # only lines whose text changed or whose clip is missing
 *   node scripts/generate-speech-clips.mjs --all      # every line
 *
 * Needs ffmpeg and a Rust toolchain on PATH. Lines are spoken by the app's own speech engine
 * (`src-tauri/examples/speech_clip.rs`); its first run downloads the Kokoro model into `src-tauri/target/speech-models`.
 */
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const clipsDir = join(root, "src/lib/speech/clips");
const manifestPath = join(clipsDir, "manifest.json");
const events = JSON.parse(readFileSync(join(root, "src/lib/i18n/locales/en.json"), "utf8")).speech.events;

const voice = "af_heart";
const speed = 1;
const model = "kokoro-multi-lang-v1_0";
const dtype = "fp32";
/**
 * Repairs the odd one-sample click Kokoro's vocoder leaves in a word, keeps a little of the lead-in so words starting
 * with "s" aren't cut mid-hiss, fades in from silence, and tames sharp sibilants and clicky "t"/"k" bursts with a
 * de-esser, a gentle high shelf and a low-pass above the voice. VBR MP3 keeps the hiss free of low-bitrate artefacts.
 */
const filters = [
  "adeclick=w=55:o=75",
  "silenceremove=start_periods=1:start_threshold=-50dB:start_silence=0.06",
  "areverse",
  "silenceremove=start_periods=1:start_threshold=-50dB:start_silence=0.08",
  "areverse",
  "afade=t=in:d=0.012",
  "deesser=i=0.5:m=0.5:f=0.5",
  "highshelf=f=7000:g=-3",
  "lowpass=f=9500",
].join(",");
/**
 * Lines Kokoro renders more cleanly as a full sentence: without the full stop, the final "d"/"k" of these comes out as
 * a sharp pop after a short silence. Only lines measured to improve are listed; for others the full stop is neutral
 * or worse.
 */
const renderWithFullStop = new Set(["mute", "deafen", "back"]);
const spokenText = (sound, text) => renderWithFullStop.has(sound) ? `${text}.` : text;
const encoding = ["-ac", "1", "-ar", "24000", "-c:a", "libmp3lame", "-q:a", "2"];
const processing = `${filters} ${encoding.join(" ")}`;

const previous = existsSync(manifestPath) ? JSON.parse(readFileSync(manifestPath, "utf8")) : { lines: {} };
const sameVoice = previous.voice === voice && previous.speed === speed && previous.model === model && previous.dtype === dtype
  && previous.processing === processing;
const all = process.argv.includes("--all") || !sameVoice;
const pending = Object.entries(events)
  .filter(([sound, text]) => all || previous.lines[sound] !== text || previous.rendered?.[sound] !== spokenText(sound, text)
    || !existsSync(join(clipsDir, `${sound}.mp3`)));

if (!pending.length) {
  console.log("Every clip is up to date.");
} else {
  const tauri = join(root, "src-tauri");
  execFileSync("cargo", ["build", "--release", "--quiet", "--example", "speech_clip"], { cwd: tauri, stdio: "inherit" });
  const speak = join(tauri, "target/release/examples", process.platform === "win32" ? "speech_clip.exe" : "speech_clip");
  const scratch = mkdtempSync(join(tmpdir(), "korero-speech-"));
  try {
    for (const [sound, text] of pending) {
      const wav = join(scratch, `${sound}.wav`);
      execFileSync(speak, [voice, String(speed), wav, spokenText(sound, text)], { stdio: ["ignore", "ignore", "inherit"] });
      // Mono MP3 decodes everywhere the app runs.
      execFileSync("ffmpeg", ["-v", "error", "-y", "-i", wav, "-af", filters, ...encoding, join(clipsDir, `${sound}.mp3`)]);
      console.log(`${sound}: ${text}`);
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

const sorted = Object.keys(events).sort();
const lines = Object.fromEntries(sorted.map((sound) => [sound, events[sound]]));
const rendered = Object.fromEntries(sorted.map((sound) => [sound, spokenText(sound, events[sound])]));
writeFileSync(manifestPath, `${JSON.stringify({ voice, speed, model, dtype, processing, lines, rendered }, null, 2)}\n`);
