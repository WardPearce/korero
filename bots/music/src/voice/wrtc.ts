import { createRequire } from "node:module";

/** 16-bit PCM handed to libwebrtc, normally 10 ms per call. */
export interface AudioData {
  samples: Int16Array;
  sampleRate: number;
  bitsPerSample?: number;
  channelCount?: number;
  numberOfFrames?: number;
}

export interface NativeAudioSource {
  createTrack(): MediaStreamTrack;
  onData(data: AudioData): void;
}

export interface NativeAudioSink {
  stop(): void;
  ondata: ((data: AudioData) => void) | null;
}

interface WrtcModule {
  RTCPeerConnection: typeof RTCPeerConnection;
  MediaStream: typeof MediaStream;
  MediaStreamTrack: typeof MediaStreamTrack;
  RTCSessionDescription: typeof RTCSessionDescription;
  RTCIceCandidate: typeof RTCIceCandidate;
  nonstandard: {
    RTCAudioSource: new () => NativeAudioSource;
    RTCAudioSink: new (track: MediaStreamTrack) => NativeAudioSink;
  };
}

let loaded: WrtcModule | undefined;

/**
 * Loads node-webrtc and exposes the globals mediasoup-client's Chrome111 handler expects.
 * mediasoup-client creates `RTCPeerConnection` and `MediaStream` from globals, so this must run before a Device is created.
 */
export function webrtc(): WrtcModule {
  if (loaded) return loaded;
  const module = createRequire(import.meta.url)("@roamhq/wrtc") as WrtcModule;
  const globals = globalThis as Record<string, unknown>;
  for (const name of ["RTCPeerConnection", "MediaStream", "MediaStreamTrack", "RTCSessionDescription", "RTCIceCandidate"] as const) {
    globals[name] ??= module[name];
  }
  loaded = module;
  return module;
}
