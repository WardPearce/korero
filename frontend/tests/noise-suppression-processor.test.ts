import { beforeAll, expect, test } from "bun:test";

type Message = { data: unknown };
type Frame = { sequence: number; samples: Float32Array };
type Processor = {
  port: { onmessage(event: Message): void };
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean;
};

const globals = globalThis as Record<string, unknown>;
const messages: unknown[] = [];
let Processor: new () => Processor;

beforeAll(async () => {
  globals.sampleRate = 48000;
  globals.AudioWorkletProcessor = class {
    port = { postMessage: (message: unknown) => messages.push(message), close() {} };
  };
  globals.registerProcessor = (_name: string, processor: typeof Processor) => { Processor = processor; };
  const worklet = "../src/lib/media/noise-suppression-processor.js";
  await import(worklet);
});

function connect() {
  messages.length = 0;
  const processor = new Processor();
  const frames: Frame[] = [];
  const worker = {
    onmessage: (_event: Message) => {},
    postMessage: ({ sequence, samples }: Frame) => frames.push({ sequence, samples: samples.slice() }),
    close() {},
  };
  processor.port.onmessage({ data: worker });
  worker.onmessage({ data: { type: "ready" } });
  return { processor, frames, worker };
}

function render(processor: Processor, value: number) {
  const output = new Float32Array(512);
  const quantum = new Float32Array(128).fill(value);
  for (let offset = 0; offset < output.length; offset += quantum.length) {
    processor.process([[quantum]], [[output.subarray(offset, offset + quantum.length)]]);
  }
  return output;
}

test("plays each processed frame at the same delay and discards late frames", () => {
  const { processor, frames, worker } = connect();
  expect(messages).toEqual([{ type: "ready" }]);
  expect(render(processor, 1)).toEqual(new Float32Array(512));
  worker.onmessage({ data: { sequence: 0, samples: new Float32Array(512) } });
  expect(render(processor, 2)).toEqual(new Float32Array(512));
  expect(render(processor, 3)).toEqual(new Float32Array(512));
  // Frame 1 missed playback. Use its latency-aligned dry input, frame 0.
  expect(render(processor, 4)).toEqual(new Float32Array(512).fill(1));
  worker.onmessage({ data: { sequence: 1, samples: new Float32Array(512).fill(0.25) } });
  worker.onmessage({ data: { sequence: 2, samples: new Float32Array(512).fill(0.5) } });
  expect(render(processor, 5)).toEqual(new Float32Array(512).fill(0.5));
  expect(frames.map(({ sequence, samples }) => [sequence, samples[0]])).toEqual([[0, 1], [1, 2], [2, 3], [3, 4], [4, 5]]);
});

test("reports an overloaded worker and passes audio through while capture restores Chromium suppression", () => {
  const { processor, frames } = connect();
  for (let sequence = 0; sequence < 4; sequence++) render(processor, 1);
  expect(frames).toHaveLength(3);
  expect(messages).toEqual([{ type: "ready" }, { type: "error", message: "FastEnhancer missed its audio processing deadline." }]);
  expect(render(processor, 0.5)).toEqual(new Float32Array(512).fill(0.5));
  processor.port.onmessage({ data: "dispose" });
  expect(processor.process([], [[new Float32Array(128)]])).toBe(false);
});
