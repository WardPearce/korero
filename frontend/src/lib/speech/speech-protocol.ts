/** Messages between the speech engine and its Kokoro worker. */
export type SpeechBackend = "webgpu" | "wasm";

export type WorkerRequest =
  | { type: "load" }
  | { type: "speak"; id: number; text: string; voice: string; speed: number }
  | { type: "cancel"; id: number };

export type WorkerResponse =
  | { type: "progress"; file: string; loaded: number; total: number }
  | { type: "ready"; backend: SpeechBackend }
  | { type: "chunk"; id: number; samples: Float32Array; sampleRate: number }
  | { type: "done"; id: number }
  | { type: "error"; id?: number; message: string };
