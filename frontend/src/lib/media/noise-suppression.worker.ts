/// <reference lib="webworker" />
/// <reference path="../../../node_modules/onnxruntime-web/types.d.ts" />
import { env, InferenceSession, Tensor } from "onnxruntime-web";
import ortMjs from "#ort-mjs?url";
import ortWasm from "#ort-wasm?url";

env.wasm.numThreads = 1;
env.wasm.wasmPaths = {
  mjs: new URL(ortMjs, self.location.href).href,
  wasm: new URL(ortWasm, self.location.href).href,
};

self.onmessage = async ({ data: { model, port } }: MessageEvent<{ model: Uint8Array; port: MessagePort }>) => {
  const fail = (error: unknown) => {
    port.postMessage({ type: "error", message: error instanceof Error ? error.message : String(error) });
    port.close();
  };
  try {
    const session = await InferenceSession.create(model, { executionProviders: ["wasm"] });
    const input = new Tensor("float32", new Float32Array(512), [1, 512]);
    const cacheShapes = [[1, 512], [1, 512], [1, 36, 36], [1, 36, 36], [1, 36, 36]];
    const feeds: Record<string, Tensor> = { wav_in: input };
    for (const [index, shape] of cacheShapes.entries()) {
      feeds[`cache_in_${index}`] = new Tensor("float32", new Float32Array(shape.reduce((size, length) => size * length, 1)), shape);
    }
    await session.run(feeds);
    // Recurrent state belongs to a single capture. Process its frames in order even if inference is delayed.
    let pending = Promise.resolve();
    port.onmessage = ({ data: { sequence, samples } }: MessageEvent<{ sequence: number; samples: Float32Array }>) => {
      pending = pending.then(async () => {
        input.data.set(samples);
        const output = await session.run(feeds);
        for (const index of cacheShapes.keys()) feeds[`cache_in_${index}`] = output[`cache_out_${index}`];
        const samplesOut = output.wav_out.data;
        if (!(samplesOut instanceof Float32Array) || samplesOut.length !== input.data.length) {
          throw new Error("Invalid FastEnhancer output frame.");
        }
        port.postMessage({ sequence, samples: samplesOut }, [samplesOut.buffer as ArrayBuffer]);
      }).catch(fail);
    };
    port.postMessage({ type: "ready" });
  } catch (error) {
    fail(error);
  }
};
