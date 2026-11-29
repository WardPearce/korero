declare const currentTime: number;
declare const sampleRate: number;

declare class AudioWorkletProcessor {
  readonly port: MessagePort;
}

declare function registerProcessor<T>(name: string, processor: new (options: { processorOptions: T }) => AudioWorkletProcessor): void;
