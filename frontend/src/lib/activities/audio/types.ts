/**
 * Game sound contracts. A game describes each sound as a short recipe played on a small kit of synthesised
 * instruments; it never creates audio nodes or touches Tone.js itself.
 */

/** Synthesised instruments a recipe can play. Times are seconds after the sound starts; velocity is 0-1. */
export interface SoundKit {
  /** A soft triangle pluck, for selection and turn cues. */
  tone(note: string, duration: number, at?: number, velocity?: number): void;
  /** A gentle FM chime, for results and notable moments. */
  bell(note: string, duration: number, at?: number, velocity?: number): void;
  /** A short pitched knock, for pieces landing on a board. */
  wood(note: string, duration: number, at?: number, velocity?: number): void;
  /** Filtered noise, for dice, shuffles and swishes. `frequency` is the band centre; `sweepTo` glides it. */
  noise(duration: number, at?: number, options?: { frequency?: number; sweepTo?: number; q?: number; velocity?: number }): void;
}

export type SoundRecipe = (kit: SoundKit) => void;

/** A game's sounds by name. Names shared across games use {@link SharedSound}. */
export type SoundBank = Record<string, SoundRecipe>;

/** Sound names every game can rely on; a game's bank may replace any of them. */
export type SharedSound = "select" | "move" | "capture" | "dice" | "invalid" | "turn" | "countdown" | "victory" | "defeat" | "draw" |
  "gameStart" | "gameEnd";

/** What a game scene may do with sound: play by name. Volume and muting belong to the shared preference. */
export interface GameSounds {
  play(sound: string): void;
  stopAll(): void;
}
