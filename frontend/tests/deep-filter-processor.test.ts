import { beforeAll, expect, test } from "bun:test";
import { readFile } from "node:fs/promises";

interface Processor {
  port: { onmessage(event: { data: unknown }): void };
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean;
}
type ProcessorClass = new (options: { processorOptions: { module: WebAssembly.Module; attenuationLimit: number } }) => Processor;

const globals = globalThis as Record<string, unknown>;
const messages: unknown[] = [];
let Processor: ProcessorClass;
let module: WebAssembly.Module;

beforeAll(async () => {
  globals.sampleRate = 48000;
  globals.AudioWorkletProcessor = class {
    port = { postMessage: (message: unknown) => messages.push(message), close() {} };
  };
  globals.registerProcessor = (_name: string, processor: ProcessorClass) => { Processor = processor; };
  // A worklet script rather than a module: it registers the processor as a side effect.
  const worklet = "../src/lib/media/deep-filter-processor.js";
  await import(worklet);
  const wasm = new URL("../electron/vendor/deepfilternet/df_bg.wasm", import.meta.url);
  module = await WebAssembly.compile(await readFile(wasm));
});

function noise(seconds: number) {
  let seed = 1;
  return Float32Array.from({ length: 48000 * seconds }, () => {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    return (seed / 2 ** 31 - 0.5) * 0.2;
  });
}

function run(processor: Processor, signal: Float32Array) {
  const result = new Float32Array(signal.length);
  for (let offset = 0; offset < signal.length; offset += 128) {
    const output = new Float32Array(128);
    processor.process([[signal.subarray(offset, offset + 128)]], [[output]]);
    result.set(output, offset);
  }
  return result;
}

const rms = (samples: Float32Array) => Math.sqrt(samples.reduce((sum, sample) => sum + sample * sample, 0) / samples.length);

test("suppresses steady noise", () => {
  messages.length = 0;
  const input = noise(3);
  const output = run(new Processor({ processorOptions: { module, attenuationLimit: 100 } }), input);
  expect(messages).toEqual([{ type: "ready" }]);
  expect(output.every(Number.isFinite)).toBe(true);
  const tail = (samples: Float32Array) => rms(samples.subarray(48000));
  expect(tail(output)).toBeLessThan(tail(input) / 10);
});

test("returns the input after a fixed delay, without gaps, when attenuation is disabled", () => {
  messages.length = 0;
  const input = noise(2);
  const output = run(new Processor({ processorOptions: { module, attenuationLimit: 0 } }), input);
  expect(messages).toEqual([{ type: "ready" }]);
  // With attenuation off, only the worklet's framing delay remains.
  const delay = 448;
  expect(rms(output.subarray(delay).map((sample, index) => sample - input[index])))
    .toBeLessThan(rms(input) / 100);
});

test("stops processing when disposed", () => {
  const processor = new Processor({ processorOptions: { module, attenuationLimit: 100 } });
  processor.port.onmessage({ data: "dispose" });
  expect(processor.process([[new Float32Array(128)]], [[new Float32Array(128)]])).toBe(false);
});

test("passes audio through and reports an error at other sample rates", () => {
  messages.length = 0;
  globals.sampleRate = 44100;
  try {
    const input = noise(1);
    const output = run(new Processor({ processorOptions: { module, attenuationLimit: 100 } }), input);
    expect(output).toEqual(input);
    expect(messages).toEqual([{ type: "error", message: "DeepFilterNet needs 48 kHz audio, not 44100 Hz." }]);
  } finally {
    globals.sampleRate = 48000;
  }
});
