const noiseWindowSeconds = 0.3;
const settlingSeconds = 0.03;
const maximumBackgroundLevel = 0.025;
const minimumOpenLevel = 0.004;
const minimumCloseLevel = 0.0025;

class VoiceProcessor extends AudioWorkletProcessor {
  /** @param {{ processorOptions: { profile: import("../preferences").AudioPreferences; whisper: boolean; reportActivity?: boolean } }} options */
  constructor({ processorOptions: { profile, whisper, reportActivity } }) {
    super();
    this.profile = profile;
    this.whisper = whisper;
    this.reportActivity = reportActivity;
    this.activityUntil = 0;
    this.automaticActive = false;
    this.automaticLevel = 0;
    /** @type {number | undefined} */
    this.noiseFloor = undefined;
    this.quietestLevel = Infinity;
    this.loudestLevel = 0;
    this.noiseWindowEnd = 0;
    this.gateUntil = 0;
    this.gateOpen = false;
    this.gain = 0;
    this.talkUntil = 0;
    this.port.onmessage = ({ data }) => {
      if (typeof data === "boolean") {
        this.talkUntil = data ? currentTime + 0.65 : 0;
      } else {
        if (data.transmitMode !== this.profile.transmitMode || data.inputLevel !== this.profile.inputLevel) {
          this.activityUntil = 0;
          if (this.automaticActive && this.reportActivity) this.port.postMessage(false);
          this.automaticActive = false;
          this.automaticLevel = 0;
          this.noiseFloor = undefined;
          this.quietestLevel = Infinity;
          this.loudestLevel = 0;
          this.noiseWindowEnd = 0;
        } else if (data.transmitMode !== "automatic") {
          this.activityUntil = 0;
        }
        this.profile = data;
        this.gateUntil = 0;
        this.gateOpen = false;
      }
    };
  }

  /** @param {number} rms @param {number} duration */
  automaticAboveThreshold(rms, duration) {
    this.automaticLevel += (rms - this.automaticLevel) * (1 - Math.exp(-duration / 0.008));
    if (this.noiseWindowEnd === 0) this.noiseWindowEnd = currentTime + settlingSeconds + noiseWindowSeconds;
    if (currentTime >= this.noiseWindowEnd) {
      const quietest = this.quietestLevel;
      const floor = this.noiseFloor;
      // Pauses lower the estimate quickly. Raising it requires low, steady sound.
      if (quietest <= maximumBackgroundLevel) {
        if (floor === undefined) this.noiseFloor = quietest;
        else if (quietest < floor) this.noiseFloor = floor + (quietest - floor) * 0.5;
        else if (this.loudestLevel <= quietest * 1.5) this.noiseFloor = floor + (quietest - floor) * 0.25;
      }
      this.quietestLevel = Infinity;
      this.loudestLevel = 0;
      this.noiseWindowEnd = currentTime + noiseWindowSeconds;
    }
    if (currentTime >= this.noiseWindowEnd - noiseWindowSeconds) {
      this.quietestLevel = Math.min(this.quietestLevel, this.automaticLevel);
      this.loudestLevel = Math.max(this.loudestLevel, this.automaticLevel);
    }
    const floor = this.noiseFloor;
    if (floor === undefined) return this.automaticLevel >= (this.automaticActive ? 0.007 : 0.012);
    const threshold = this.automaticActive
      ? Math.max(minimumCloseLevel, floor * 1.5)
      : Math.max(minimumOpenLevel, floor * 2.5);
    return this.automaticLevel >= threshold;
  }

  /** @param {Float32Array[][]} inputs @param {Float32Array[][]} outputs */
  process(inputs, outputs) {
    const input = inputs[0][0];
    const output = outputs[0][0];
    if (!input || !output) return true;
    const profile = this.profile;
    const mode = profile.transmitMode;
    const level = profile.inputLevel / 100;
    const needsTalk = this.whisper || mode === "pushToTalk" || mode === "toggleToTalk";
    if (needsTalk && currentTime >= this.talkUntil) {
      this.gain = 0;
      output.fill(0);
      return true;
    }

    let active = true;
    if (!this.whisper && (mode === "automatic" || mode === "activity")) {
      let aboveActivity;
      if (mode === "automatic") {
        let power = 0;
        for (const sample of input) power += sample * sample;
        aboveActivity = this.automaticAboveThreshold(Math.sqrt(power / input.length) * level, input.length / sampleRate);
      } else {
        let peak = 0;
        for (const sample of input) peak = Math.max(peak, Math.abs(sample));
        aboveActivity = peak * level >= profile.activityThreshold / 100;
      }
      if (aboveActivity) this.activityUntil = currentTime + profile.activityHoldMs / 1000;
      active = aboveActivity || currentTime < this.activityUntil;
      if (mode === "automatic" && active !== this.automaticActive) {
        this.automaticActive = active;
        if (this.reportActivity) this.port.postMessage(active);
      }
    }
    let gain = active ? 1 : 0;
    if (profile.noiseGate) {
      const threshold = 10 ** ((profile.gateThresholdDb - (this.gateOpen ? 3 : 0)) / 20);
      const aboveGate = input.some((sample) => Math.abs(sample) * level >= threshold);
      if (aboveGate) this.gateUntil = currentTime + profile.gateHoldMs / 1000;
      this.gateOpen = aboveGate || currentTime < this.gateUntil;
      if (!this.gateOpen) gain *= 10 ** (-profile.gateAttenuationDb / 20);
    }
    const step = (gain - this.gain) / output.length;
    for (let i = 0; i < output.length; i++) {
      output[i] = input[i] * level * (this.gain + step * (i + 1));
    }
    this.gain = gain;
    return true;
  }
}

registerProcessor("korero-voice", VoiceProcessor);
