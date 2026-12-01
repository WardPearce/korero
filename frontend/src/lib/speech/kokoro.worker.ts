/// <reference lib="webworker" />
/**
 * Runs Kokoro off the main thread: generating a sentence takes long enough on the CPU to stall the interface
 * and voice. The model and voices download from Hugging Face on first load and stay in the browser's cache.
 */
import { env as transformersEnv } from "@huggingface/transformers";
import { env, KokoroTTS, TextSplitterStream } from "kokoro-js";
// Keep downloads in persistent Cache Storage so restarts and later sessions use the on-device model.
transformersEnv.useBrowserCache = true;
// ONNX Runtime would fetch its WebAssembly from a CDN; the app ships its own copy instead.
import ortMjs from "#ort-mjs?url";
import ortWasm from "#ort-wasm?url";
import type { SpeechBackend, WorkerRequest, WorkerResponse } from "./speech-protocol";

env.wasmPaths = {
  mjs: new URL(ortMjs, self.location.href).href,
  wasm: new URL(ortWasm, self.location.href).href,
};

const modelId = "onnx-community/Kokoro-82M-v1.0-ONNX";
let model: Promise<KokoroTTS> | undefined;
let backend: SpeechBackend = "wasm";
const cancelled = new Set<number>();

const post = (message: WorkerResponse, transfer: Transferable[] = []) => self.postMessage(message, transfer);

async function webGpuAvailable() {
  const gpu = (navigator as Navigator & {
    gpu?: { requestAdapter(options?: { powerPreference?: string }): Promise<unknown> };
  }).gpu;
  if (!gpu) return false;
  try {
    return Boolean(await gpu.requestAdapter({ powerPreference: "high-performance" }));
  } catch {
    return false;
  }
}

async function createModel() {
  backend = await webGpuAvailable() ? "webgpu" : "wasm";
  try {
    return await KokoroTTS.from_pretrained(modelId, {
      // Kokoro recommends FP32 on WebGPU; the quantized model keeps the CPU fallback smaller.
      dtype: backend === "webgpu" ? "fp32" : "q8",
      device: backend,
      progress_callback: (progress) => {
        if (progress.status === "progress") post({ type: "progress", file: progress.file, loaded: progress.loaded, total: progress.total });
      },
    });
  } catch (error) {
    if (backend === "wasm") throw error;
    // Some browsers expose WebGPU but cannot create this model's device or shaders.
    console.warn("Kokoro WebGPU initialization failed; falling back to WASM.", error);
    backend = "wasm";
    return KokoroTTS.from_pretrained(modelId, {
      dtype: "q8",
      device: "wasm",
      progress_callback: (progress) => {
        if (progress.status === "progress") post({ type: "progress", file: progress.file, loaded: progress.loaded, total: progress.total });
      },
    });
  }
}

function load() {
  model ??= createModel().catch((error: unknown) => {
    model = undefined;
    throw error;
  });
  return model;
}

async function speak(id: number, text: string, voice: string, speed: number) {
  const tts = await load();
  // Close an explicit splitter: kokoro-js leaves its internally created string stream open, so `done` never arrives.
  // Streaming sentence by sentence lets the first one play while the rest are generated.
  const splitter = new TextSplitterStream();
  splitter.push(text);
  splitter.close();
  for await (const { audio } of tts.stream(splitter, { voice: voice as never, speed })) {
    if (cancelled.has(id)) break;
    const samples = audio.audio as Float32Array;
    post({ type: "chunk", id, samples, sampleRate: audio.sampling_rate }, [samples.buffer]);
  }
}

self.onmessage = async ({ data }: MessageEvent<WorkerRequest>) => {
  if (data.type === "cancel") {
    cancelled.add(data.id);
    return;
  }
  try {
    if (data.type === "load") {
      await load();
      post({ type: "ready", backend });
    } else {
      await speak(data.id, data.text, data.voice, data.speed);
      post({ type: "done", id: data.id });
    }
  } catch (error) {
    post({ type: "error", id: data.type === "speak" ? data.id : undefined, message: error instanceof Error ? error.message : String(error) });
  } finally {
    if (data.type === "speak") cancelled.delete(data.id);
  }
};
