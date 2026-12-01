import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { defaultAudio, type AudioPreferences } from "../src/lib/preferences";

interface Processor {
  port: { onmessage(event: { data: AudioPreferences | boolean }): void };
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean;
}

type ProcessorClass = new (options: {
  processorOptions: { profile: AudioPreferences; whisper: boolean; reportActivity: boolean; reportSpeaking?: boolean };
}) => Processor;

const worklet = readFileSync(new URL("../src/lib/media/voice-processor.js", import.meta.url), "utf8");

function microphone(profile = defaultAudio, whisper = false, sampleRate = 48000, reportSpeaking = false) {
  const events: (boolean | { speaking: boolean })[] = [];
  const globals = {
    currentTime: 0,
    sampleRate,
    AudioWorkletProcessor: class {
      port = { postMessage: (event: boolean | { speaking: boolean }) => events.push(event) };
    },
    registerProcessor: (_name: string, Processor: ProcessorClass) => Processor,
  };
  const Processor = runInNewContext(worklet, globals) as ProcessorClass;
  const processor = new Processor({ processorOptions: { profile, whisper, reportActivity: true, reportSpeaking } });
  const input = new Float32Array(128);
  const output = new Float32Array(128);

  return {
    events,
    send(data: AudioPreferences | boolean) { processor.port.onmessage({ data }); },
    run(amplitude: number, milliseconds: number) {
      const frames = Math.ceil(sampleRate * milliseconds / 1000 / input.length);
      const audible: boolean[] = [];
      for (let frame = 0; frame < frames; frame++) {
        for (let i = 0; i < input.length; i++) {
          const sample = globals.currentTime * sampleRate + i;
          input[i] = amplitude * Math.sin(2 * Math.PI * 240 * sample / sampleRate);
        }
        processor.process([[input]], [[output]]);
        audible.push(output.some((sample) => sample !== 0));
        globals.currentTime += input.length / sampleRate;
      }
      return audible;
    },
  };
}

test("defaults to automatic activation and cuts low static and brief spikes", () => {
  expect(defaultAudio.transmitMode).toBe("automatic");
  const mic = microphone();
  expect(mic.run(0.012, 500)).not.toContain(true);
  expect(mic.run(0.024, 2)).not.toContain(true);
  expect(mic.run(0.012, 500)).not.toContain(true);
  expect(mic.events).toEqual([]);
});

test("opens promptly, uses a lower cutoff threshold, and holds across a short pause", () => {
  const mic = microphone(defaultAudio, false, 44100);
  expect(mic.run(0.014, 400)).not.toContain(true);
  expect(mic.run(0.06, 20)).toContain(true);
  expect(mic.run(0.025, 300)).not.toContain(false);
  expect(mic.run(0.003, 120)).not.toContain(false);
  expect(mic.run(0.06, 50)).not.toContain(false);
  expect(mic.run(0.003, 500).at(-1)).toBe(false);
  expect(mic.events).toEqual([true, false]);
});

test("opens for quiet speech and stays open through changes in its level", () => {
  const mic = microphone();
  expect(mic.run(0.0015, 500)).not.toContain(true);
  expect(mic.run(0.008, 30)).toContain(true);
  for (let syllable = 0; syllable < 16; syllable++) {
    expect(mic.run(0.016, 80)).not.toContain(false);
    expect(mic.run(0.006, 80)).not.toContain(false);
  }
  expect(mic.run(0.0015, 500).at(-1)).toBe(false);
  expect(mic.events).toEqual([true, false]);
});

test("keeps transmitting a sustained loud signal and a quieter ending", () => {
  const mic = microphone();
  mic.run(0.0015, 500);
  expect(mic.run(0.35, 30)).toContain(true);
  expect(mic.run(0.35, 3000)).not.toContain(false);
  expect(mic.run(0.008, 400)).not.toContain(false);
  expect(mic.run(0.0015, 500).at(-1)).toBe(false);
  expect(mic.events).toEqual([true, false]);
});

test("adapts to louder background noise and becomes more sensitive when it drops", () => {
  const mic = microphone();
  mic.run(0.005, 600);
  expect(mic.run(0.024, 30)).toContain(true);
  expect(mic.run(0.024, 2200).at(-1)).toBe(false);
  expect(mic.run(0.042, 80)).not.toContain(true);
  expect(mic.run(0.09, 80)).toContain(true);
  mic.run(0.005, 1600);
  expect(mic.run(0.024, 30)).toContain(true);
});

test("changing modes clears automatic activation without gating an open mic or whisper shortcut", () => {
  const mic = microphone();
  mic.run(0.06, 40);
  mic.send({ ...defaultAudio, transmitMode: "open" });
  expect(mic.run(0.003, 300)).not.toContain(false);
  mic.send(defaultAudio);
  expect(mic.run(0.003, 30).at(-1)).toBe(false);
  expect(mic.events).toEqual([true, false]);

  const whisper = microphone(defaultAudio, true);
  expect(whisper.run(0.003, 30)).not.toContain(true);
  whisper.send(true);
  expect(whisper.run(0.003, 30)).not.toContain(false);
});

function speakingReports(events: (boolean | { speaking: boolean })[]) {
  return events.flatMap((event) => typeof event === "object" ? [event.speaking] : []);
}

test("reports local speaking from the transmitted signal and holds it briefly", () => {
  const mic = microphone({ ...defaultAudio, transmitMode: "open" }, false, 48000, true);
  mic.run(0.0005, 300);
  expect(speakingReports(mic.events)).toEqual([]);
  mic.run(0.05, 100);
  expect(speakingReports(mic.events)).toEqual([true]);
  mic.run(0, 200);
  expect(speakingReports(mic.events)).toEqual([true]);
  mic.run(0, 200);
  expect(speakingReports(mic.events)).toEqual([true, false]);
});

test("reports speaking only while a push-to-talk key is held", () => {
  const mic = microphone({ ...defaultAudio, transmitMode: "pushToTalk" }, false, 48000, true);
  mic.run(0.05, 100);
  expect(speakingReports(mic.events)).toEqual([]);
  mic.send(true);
  mic.run(0.05, 100);
  mic.send(false);
  mic.run(0.05, 20);
  expect(speakingReports(mic.events)).toEqual([true, false]);
});

test("does not report speaking unless asked", () => {
  const mic = microphone({ ...defaultAudio, transmitMode: "open" });
  mic.run(0.05, 100);
  expect(speakingReports(mic.events)).toEqual([]);
});
