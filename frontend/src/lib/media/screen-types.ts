import type { ScreenShare } from "korero-chat/source";
import type { NativeCapture, NativeScreenPlayback } from "./native-screen";

export type VideoSource = "screen" | "camera";
export type ScreenCapture = MediaStream | NativeCapture;
export type ScreenVideo = MediaStream | NativeScreenPlayback;

export interface ScreenSettings {
  resolution: number | null;
  frameRate: number;
  videoBitrate: number;
  audio: boolean;
  audioBitrate: number;
}

export interface ScreenInput {
  capture: ScreenCapture;
  audioTrack?: MediaStreamTrack;
  volume: number;
}

export interface ScreenSubscription {
  stream: Promise<ScreenVideo>;
  setAudioProducer(producerId?: string): void;
  close(): Promise<void>;
}

export interface ScreenShareEngine {
  share(input: ScreenInput, settings: ScreenSettings): Promise<string>;
  updateShare(input: ScreenInput, settings: ScreenSettings): Promise<string | undefined>;
  watch(share: ScreenShare): ScreenSubscription;
  setVolume?(level: number): void;
  producerChanged?(handler: (id: string) => void): void;
  close(): Promise<void>;
}
