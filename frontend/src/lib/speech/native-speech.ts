import { Channel } from "@tauri-apps/api/core";
import { invokeHost, tauriApp } from "#lib/connection/tauri";

/**
 * The Tauri host's Sherpa-ONNX speech engine. Models download into the app's data folder on first use and load
 * on a dedicated native worker; speech arrives sentence by sentence as raw 32-bit float samples.
 */

/** Speech runs in the native Tauri app; other builds play only the pre-recorded announcements. */
export const nativeSpeechAvailable = () => tauriApp();

/** Downloads `voice`'s model if needed and loads it. `onProgress` gets bytes downloaded so far and the total. */
export function prepareSpeech(voice: string, onProgress: (loaded: number, total: number) => void) {
  const progress = new Channel<{ loaded: number; total: number }>(({ loaded, total }) => onProgress(loaded, total));
  return invokeHost<{ sampleRate: number }>("speech_prepare", { voice, progress });
}

/**
 * Speaks `text`, calling `onChunk` with each sentence as soon as it is generated. Resolves once every chunk has
 * been delivered, to false if the request was cancelled part way.
 */
export async function speakNative(id: number, text: string, voice: string, speed: number, onChunk: (samples: Float32Array) => void) {
  let received = 0;
  let expected = Infinity;
  let delivered!: () => void;
  const allDelivered = new Promise<void>((resolve) => { delivered = resolve; });
  const audio = new Channel<ArrayBuffer>((data) => {
    onChunk(new Float32Array(data));
    if (++received >= expected) delivered();
  });
  const { chunks, complete } = await invokeHost<{ chunks: number; complete: boolean }>("speech_speak", { id, text, voice, speed, audio });
  expected = chunks;
  if (received >= expected) delivered();
  await allDelivered;
  return complete;
}

/** Cancels request `id` and every earlier one. */
export const cancelSpeech = (id: number) => invokeHost<void>("speech_cancel", { id });

/** Unloads the model to free its memory; the download stays cached. */
export const releaseSpeech = () => invokeHost<void>("speech_release");
