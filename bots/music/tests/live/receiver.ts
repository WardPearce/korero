import type { KoreroClient } from "korero-chat";
import { Device } from "mediasoup-client";
import type { RtpCapabilities, Transport, TransportOptions } from "mediasoup-client/types";
import { webrtc } from "../../src/voice/wrtc.ts";

/** Power of one frequency in a block of samples (Goertzel), normalised by block length. */
export function tonePower(samples: Float64Array, sampleRate: number, frequency: number) {
  const coefficient = 2 * Math.cos((2 * Math.PI * frequency) / sampleRate);
  let previous = 0;
  let before = 0;
  for (const sample of samples) {
    const current = sample + coefficient * previous - before;
    before = previous;
    previous = current;
  }
  return (previous * previous + before * before - coefficient * previous * before) / (samples.length * samples.length);
}

/** Finds the strongest frequency between 100 Hz and 2 kHz in 10 Hz steps. */
export function dominantFrequency(samples: Float64Array, sampleRate: number) {
  let best = 0;
  let bestPower = -1;
  for (let frequency = 100; frequency <= 2000; frequency += 10) {
    const power = tonePower(samples, sampleRate, frequency);
    if (power > bestPower) { best = frequency; bestPower = power; }
  }
  return best;
}

export function rms(samples: Float64Array) {
  let sum = 0;
  for (const sample of samples) sum += sample * sample;
  return Math.sqrt(sum / Math.max(1, samples.length));
}

/**
 * A second Korero client that consumes the bot's microphone producer and decodes it to PCM through libwebrtc,
 * the same way a listening member's client would.
 */
export class Listener {
  private transport?: Transport;
  private chunks: Float64Array[] = [];
  private sampleRate = 48_000;
  private sinks: { stop(): void }[] = [];

  private readonly client: KoreroClient;

  constructor(client: KoreroClient) {
    this.client = client;
  }

  async start(producerConnectionId: string, timeoutMs = 10_000) {
    const wrtc = webrtc();
    const { iceServers, ...routerRtpCapabilities } =
      await this.client.rpc<RtpCapabilities & { iceServers?: RTCIceServer[] }>("media.capabilities", { kind: "video" });
    const device = await Device.factory({ handlerName: "Chrome111" });
    await device.load({ routerRtpCapabilities });
    const options = await this.client.rpc<TransportOptions>("media.transport.create", { direction: "receive" });
    const transport = device.createRecvTransport({ ...options, ...(iceServers ? { iceServers } : {}) });
    this.transport = transport;
    transport.on("connect", ({ dtlsParameters }, accept, reject) => {
      this.client.rpc("media.transport.connect", { transportId: transport.id, dtlsParameters }).then(() => accept(), reject);
    });
    const deadline = Date.now() + timeoutMs;
    let producerId: string | undefined;
    while (!producerId && Date.now() < deadline) {
      const producers = await this.client.rpc<{ producerId: string; connectionId: string }[]>("media.producers", {});
      producerId = producers.find((entry) => entry.connectionId === producerConnectionId)?.producerId;
      if (!producerId) await new Promise((done) => setTimeout(done, 200));
    }
    if (!producerId) throw new Error("The bot's audio producer never appeared");
    const parameters = await this.client.rpc<Parameters<Transport["consume"]>[0]>("media.consumer.create", {
      transportId: transport.id, producerId, rtpCapabilities: device.recvRtpCapabilities,
    });
    const consumer = await transport.consume(parameters);
    await this.client.rpc("media.consumer.resume", { consumerId: consumer.id });
    const sink = new wrtc.nonstandard.RTCAudioSink(consumer.track);
    this.sinks.push(sink);
    sink.ondata = ({ samples, sampleRate, channelCount = 1 }) => {
      this.sampleRate = sampleRate;
      const mono = new Float64Array(samples.length / channelCount);
      for (let index = 0; index < mono.length; index++) mono[index] = samples[index * channelCount]! / 32768;
      this.chunks.push(mono);
    };
    return producerId;
  }

  /** Discards what has been heard so far. */
  reset() { this.chunks = []; }

  /** The decoded audio received since the last reset. */
  heard() {
    const length = this.chunks.reduce((sum, chunk) => sum + chunk.length, 0);
    const all = new Float64Array(length);
    let offset = 0;
    for (const chunk of this.chunks) { all.set(chunk, offset); offset += chunk.length; }
    return { samples: all, sampleRate: this.sampleRate, seconds: length / this.sampleRate };
  }

  close() {
    for (const sink of this.sinks) sink.stop();
    this.transport?.close();
  }
}
