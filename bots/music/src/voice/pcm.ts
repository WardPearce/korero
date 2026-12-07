/** The PCM layout FFmpeg produces and libwebrtc consumes: 48 kHz mono signed 16-bit little-endian. */
export const sampleRate = 48_000;
export const channelCount = 1;
export const frameMs = 10;
export const frameSamples = (sampleRate / 1000) * frameMs;
export const bytesPerSample = 2;
export const frameBytes = frameSamples * bytesPerSample * channelCount;

export const bytesForMs = (ms: number) => Math.ceil(ms / frameMs) * frameBytes;

/** A FIFO of raw PCM bytes that hands out whole 10 ms frames and keeps partial frames for later. */
export class PcmBuffer {
  private chunks: Buffer[] = [];
  private offset = 0;
  private bytes = 0;

  get length() { return this.bytes; }
  get frames() { return Math.floor(this.bytes / frameBytes); }

  push(chunk: Buffer) {
    if (!chunk.length) return;
    this.chunks.push(chunk);
    this.bytes += chunk.length;
  }

  /** Removes one frame, or returns null when less than a frame is buffered. With `pad`, a final partial frame is zero-filled. */
  read(pad = false): Int16Array | null {
    if (this.bytes === 0 || (this.bytes < frameBytes && !pad)) return null;
    const frame = new Int16Array(frameSamples);
    const target = Buffer.from(frame.buffer, frame.byteOffset, frame.byteLength);
    let written = 0;
    while (written < frameBytes && this.chunks.length) {
      const head = this.chunks[0]!;
      const take = Math.min(frameBytes - written, head.length - this.offset);
      head.copy(target, written, this.offset, this.offset + take);
      written += take;
      this.offset += take;
      if (this.offset === head.length) {
        this.chunks.shift();
        this.offset = 0;
      }
    }
    this.bytes -= written;
    // A trailing odd byte cannot form a sample; it is dropped with the zero padding.
    return frame;
  }

  clear() {
    this.chunks = [];
    this.offset = 0;
    this.bytes = 0;
  }
}

/** Maps the 0–100 user volume to a gain. A squared curve tracks perceived loudness better than a linear one. */
export function volumeGain(volume: number) {
  const level = Math.min(100, Math.max(0, volume)) / 100;
  return level * level;
}

/** Scales samples in place, clamping to the 16-bit range. */
export function applyGain(samples: Int16Array, gain: number) {
  if (gain === 1) return samples;
  for (let index = 0; index < samples.length; index++) {
    const value = Math.round(samples[index]! * gain);
    samples[index] = value > 32767 ? 32767 : value < -32768 ? -32768 : value;
  }
  return samples;
}

/** Produces a continuous sine tone in 10 ms frames, for testing the media path without YouTube. */
export function toneFrames(frequency = 440, amplitude = 0.3) {
  let phase = 0;
  const step = (2 * Math.PI * frequency) / sampleRate;
  return () => {
    const frame = new Int16Array(frameSamples);
    for (let index = 0; index < frameSamples; index++) {
      frame[index] = Math.round(Math.sin(phase) * amplitude * 32767);
      phase += step;
      if (phase > 2 * Math.PI) phase -= 2 * Math.PI;
    }
    return frame;
  };
}
