/** Routes a share's outgoing audio through a gain stage so its level and mute apply live, without renegotiating. */
export class ShareAudioOutput {
  readonly track: MediaStreamTrack;
  readonly #context: AudioContext;
  readonly #gain: GainNode;
  readonly #input: MediaStreamTrack;
  readonly #ended = () => {
    this.stop();
    // Stopping a track locally does not fire "ended", so announce it for the producer.
    this.track.dispatchEvent(new Event("ended"));
  };

  constructor(input: MediaStreamTrack, volume: number, muted: boolean) {
    const context = new AudioContext({ sampleRate: 48000 });
    const gain = context.createGain();
    const destination = context.createMediaStreamDestination();
    context.createMediaStreamSource(new MediaStream([input])).connect(gain).connect(destination);
    gain.gain.value = muted ? 0 : volume / 100;
    this.#context = context;
    this.#gain = gain;
    this.#input = input;
    this.track = destination.stream.getAudioTracks()[0]!;
    // Mirror the input ending so the audio producer closes with it.
    input.addEventListener("ended", this.#ended, { once: true });
    void context.resume().catch(() => {});
  }

  set(volume: number, muted: boolean) {
    const context = this.#context;
    // A short ramp avoids clicks while dragging the slider.
    this.#gain.gain.setTargetAtTime(muted ? 0 : volume / 100, context.currentTime, 0.015);
  }

  stop() {
    this.#input.removeEventListener("ended", this.#ended);
    if (this.track.readyState === "ended") return;
    this.track.stop();
    void this.#context.close().catch(() => {});
  }
}
