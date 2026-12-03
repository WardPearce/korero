const frameSize = 512;
// Play each model result two hops after its input, leaving a full hop for the worker.
const workerDelay = 2;
// The model's overlap-add adds one more hop. Match that delay when playing dry audio.
const dryDelay = workerDelay + 1;

class NoiseSuppressionProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.frames = Array.from({ length: dryDelay + 1 }, () => new Float32Array(frameSize));
    this.sequence = 0;
    this.offset = 0;
    this.misses = 0;
    this.received = -1;
    this.ready = false;
    this.disposed = false;
    this.silence = new Float32Array(frameSize);
    this.output = this.silence;
    /** @type {Map<number, Float32Array<ArrayBuffer>>} */
    this.results = new Map();
    /** @type {MessagePort | undefined} */
    this.worker = undefined;

    this.port.onmessage = ({ data }) => {
      if (data === "dispose") {
        this.disposed = true;
        this.worker?.close();
        this.port.close();
        return;
      }
      const worker = /** @type {MessagePort} */ (data);
      if (sampleRate !== 48000) {
        worker.close();
        this.fail("FastEnhancer requires 48 kHz audio.");
        return;
      }
      this.worker = worker;
      worker.onmessage = ({ data }) => {
        if (data.type === "ready") {
          this.ready = true;
          this.port.postMessage(data);
        } else if (data.type === "error") this.fail(data.message);
        else {
          this.received = data.sequence;
          const next = this.sequence + Number(this.offset > 0) - workerDelay;
          if (this.received >= next) this.results.set(this.received, data.samples);
        }
      };
    };
  }

  /** @param {string} message */
  fail(message) {
    this.ready = false;
    this.worker?.close();
    this.port.postMessage({ type: "error", message });
  }

  /** @param {Float32Array[][]} inputs @param {Float32Array[][]} outputs */
  process(inputs, outputs) {
    if (this.disposed) return false;
    const input = inputs[0]?.[0];
    const output = outputs[0]?.[0];
    if (!output) return true;
    if (!this.ready) {
      if (input) output.set(input);
      return true;
    }
    let copied = 0;
    while (copied < output.length) {
      const frame = this.frames[this.sequence % this.frames.length];
      if (this.offset === 0) {
        const expected = this.sequence - workerDelay;
        const result = this.results.get(expected);
        const dry = this.sequence - dryDelay;
        this.output = result ?? (dry < 0 ? this.silence : this.frames[dry % this.frames.length]);
        this.results.delete(expected);
        this.misses = expected < 0 || result ? 0 : this.misses + 1;
      }
      const count = Math.min(frameSize - this.offset, output.length - copied);
      if (input) frame.set(input.subarray(copied, copied + count), this.offset);
      else frame.fill(0, this.offset, this.offset + count);
      output.set(this.output.subarray(this.offset, this.offset + count), copied);
      this.offset += count;
      copied += count;
      if (this.offset < frameSize) continue;
      if (this.misses >= 3 || this.sequence - this.received > 3) {
        // Bound the queue and restore the browser filter if the worker cannot keep up.
        this.fail("FastEnhancer missed its audio processing deadline.");
        break;
      }
      this.worker?.postMessage({ sequence: this.sequence, samples: frame });
      this.sequence++;
      this.offset = 0;
    }
    return true;
  }
}

registerProcessor("korero-noise-suppression", NoiseSuppressionProcessor);
