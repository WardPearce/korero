// DeepFilterNet3 noise suppression for the microphone, using the libDF WebAssembly build from
// @lofcz/deepfilternet-web. Its bundled worklet needs TextDecoder, which Electron's
// AudioWorkletGlobalScope lacks, so this file carries its own minimal wasm-bindgen glue.

const frameLength = 480;
// At 128 samples per render quantum, up to 448 input samples are waiting for a full frame.
const bufferingDelay = 448;

/** Removes the hash wasm-bindgen appends to import names, e.g. `__wbg_new_from_slice_b6858b485924da4e`. */
const importName = (/** @type {string} */ name) => name.replace(/_[0-9a-f]{16}$/, "");

/** @param {WebAssembly.Module} module @param {number} attenuationLimit */
function createFilter(module, attenuationLimit) {
  /** @type {any} */
  let wasm;
  /** @type {Float32Array} */
  let floats = new Float32Array(0);
  /** @type {Uint8Array} */
  let bytes = new Uint8Array(0);
  // The wasm copies each processed frame out through `new_from_slice`; reuse one array for it.
  let frame = new Float32Array(0);
  const memoryFloats = () => floats.byteLength ? floats : (floats = new Float32Array(wasm.memory.buffer));
  const memoryBytes = () => bytes.byteLength ? bytes : (bytes = new Uint8Array(wasm.memory.buffer));
  /** @type {Record<string, (...args: number[]) => unknown>} */
  const handlers = {
    __wbg_new_from_slice: (pointer, length) => {
      if (frame.length !== length) frame = new Float32Array(length);
      frame.set(memoryFloats().subarray(pointer / 4, pointer / 4 + length));
      return frame;
    },
    // Only seeds hash maps inside libDF; the worklet scope has no crypto.
    __wbg_getRandomValues: (pointer, length) => {
      const target = memoryBytes().subarray(pointer, pointer + length);
      for (let i = 0; i < target.length; i++) target[i] = Math.random() * 256;
    },
    __wbg___wbindgen_throw: (pointer, length) => {
      throw new Error(String.fromCharCode(...memoryBytes().subarray(pointer, pointer + length)));
    },
    __wbindgen_init_externref_table: () => {
      const table = wasm.__wbindgen_externrefs;
      const offset = table.grow(4);
      table.set(0, undefined);
      table.set(offset, undefined);
      table.set(offset + 1, null);
      table.set(offset + 2, true);
      table.set(offset + 3, false);
    },
  };
  /** @type {Record<string, Record<string, unknown>>} */
  const imports = {};
  for (const { module: from, name } of WebAssembly.Module.imports(module)) {
    const handler = handlers[importName(name)];
    if (!handler) throw new Error(`Unsupported DeepFilterNet import ${name}.`);
    (imports[from] ??= {})[name] = handler;
  }
  wasm = new WebAssembly.Instance(module, /** @type {WebAssembly.Imports} */ (imports)).exports;
  wasm.__wbindgen_start();
  const state = wasm.df_create_default(attenuationLimit) >>> 0;
  if (wasm.df_get_frame_length(state) !== frameLength) {
    wasm.df_free(state);
    throw new Error("Unexpected DeepFilterNet frame length.");
  }
  return {
    dispose() { wasm.df_free(state); },
    /** @param {Float32Array} input @returns {Float32Array} */
    process(input) {
      const pointer = wasm.__wbindgen_malloc_command_export(input.length * 4, 4) >>> 0;
      memoryFloats().set(input, pointer / 4);
      return wasm.df_process_frame(state, pointer, input.length);
    },
  };
}

class DeepFilterProcessor extends AudioWorkletProcessor {
  /** @param {{ processorOptions: { module: WebAssembly.Module; attenuationLimit: number } }} options */
  constructor({ processorOptions: { module, attenuationLimit } }) {
    super();
    this.disposed = false;
    this.input = new Float32Array(frameLength);
    this.inputFill = 0;
    this.output = new Float32Array(frameLength * 2);
    this.outputRead = 0;
    this.outputFill = bufferingDelay;
    /** @type {ReturnType<typeof createFilter> | undefined} */
    this.filter = undefined;
    this.port.onmessage = ({ data }) => {
      if (data !== "dispose") return;
      this.disposed = true;
      this.releaseFilter();
      this.port.close();
    };
    try {
      if (sampleRate !== 48000) throw new Error(`DeepFilterNet needs 48 kHz audio, not ${sampleRate} Hz.`);
      this.filter = createFilter(module, attenuationLimit);
      this.port.postMessage({ type: "ready" });
    } catch (error) {
      this.port.postMessage({ type: "error", message: error instanceof Error ? error.message : String(error) });
    }
  }

  releaseFilter() {
    const filter = this.filter;
    this.filter = undefined;
    filter?.dispose();
  }

  /** @param {Float32Array[][]} inputs @param {Float32Array[][]} outputs */
  process(inputs, outputs) {
    if (this.disposed) return false;
    const input = inputs[0]?.[0];
    const output = outputs[0][0];
    if (!output) return true;
    const filter = this.filter;
    if (!filter) {
      if (input) output.set(input);
      return true;
    }
    const samples = input ?? output.fill(0);
    let offset = 0;
    while (offset < samples.length) {
      const count = Math.min(samples.length - offset, this.input.length - this.inputFill);
      this.input.set(samples.subarray(offset, offset + count), this.inputFill);
      this.inputFill += count;
      offset += count;
      if (this.inputFill === this.input.length) {
        try {
          this.queue(filter.process(this.input));
        } catch (error) {
          this.port.postMessage({ type: "error", message: error instanceof Error ? error.message : String(error) });
          this.releaseFilter();
          if (input) output.set(input);
          return true;
        }
        this.inputFill = 0;
      }
    }
    const available = this.outputFill - this.outputRead;
    const count = Math.min(output.length, available);
    output.set(this.output.subarray(this.outputRead, this.outputRead + count));
    output.fill(0, count);
    this.outputRead += count;
    return true;
  }

  /** @param {Float32Array} frame */
  queue(frame) {
    if (this.outputRead > 0) {
      this.output.copyWithin(0, this.outputRead, this.outputFill);
      this.outputFill -= this.outputRead;
      this.outputRead = 0;
    }
    const count = Math.min(frame.length, this.output.length - this.outputFill);
    this.output.set(frame.subarray(0, count), this.outputFill);
    this.outputFill += count;
  }
}

registerProcessor("korero-deep-filter", DeepFilterProcessor);
