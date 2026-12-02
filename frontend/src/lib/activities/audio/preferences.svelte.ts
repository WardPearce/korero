import { clampGameVolume, readGameAudio, saveGameAudio, type GameAudioSettings } from "./settings";

type Listener = (settings: GameAudioSettings) => void;

/**
 * The one shared game volume preference. The Audio settings page and every activity header read and change this
 * same object, so they always agree.
 */
class GameAudioPreferences {
  private value = $state.raw<GameAudioSettings>(typeof localStorage === "undefined" ? { volume: 40, muted: false } : readGameAudio());
  /** False when the last change could not be stored. */
  saved = $state(true);
  private readonly listeners = new Set<Listener>();

  get volume() { return this.value.volume; }
  get muted() { return this.value.muted; }
  get settings() { return this.value; }

  setVolume(volume: number) {
    const next = clampGameVolume(volume);
    // Raising the volume from zero is a clear wish to hear the game again.
    this.update({ volume: next, muted: this.value.muted && next > 0 ? false : this.value.muted });
  }

  /** Muting keeps the level, so unmuting returns to it. */
  setMuted(muted: boolean) {
    this.update({ ...this.value, muted });
  }

  toggleMuted() {
    this.setMuted(!this.value.muted);
  }

  /** Calls `listener` now and after every change. Returns a function that stops listening. */
  watch(listener: Listener) {
    this.listeners.add(listener);
    listener(this.value);
    return () => { this.listeners.delete(listener); };
  }

  private update(next: GameAudioSettings) {
    if (next.volume === this.value.volume && next.muted === this.value.muted) return;
    this.value = next;
    this.saved = saveGameAudio(next);
    for (const listener of this.listeners) listener(next);
  }
}

export const gameAudioPreferences = new GameAudioPreferences();
