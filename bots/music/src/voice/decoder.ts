import { channelCount, sampleRate } from "./pcm.ts";

/**
 * FFmpeg arguments that decode whatever yt-dlp writes to stdin into raw 48 kHz mono s16le PCM on stdout.
 *
 * A pipe cannot be seeked, so resuming at `startMs` decodes and discards the start (`-ss` after `-i`). Decoding runs
 * far faster than real time, so this costs seconds of download, not minutes of waiting.
 */
export function decoderArgs(startMs = 0): string[] {
  return [
    "-hide_banner", "-nostdin", "-loglevel", "error",
    "-i", "pipe:0",
    ...(startMs > 0 ? ["-ss", (startMs / 1000).toFixed(3)] : []),
    "-vn", "-sn", "-dn",
    "-ac", String(channelCount), "-ar", String(sampleRate),
    "-f", "s16le", "-acodec", "pcm_s16le",
    "pipe:1",
  ];
}
