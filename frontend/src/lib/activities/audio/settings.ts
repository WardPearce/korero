/**
 * The game volume preference: one level and mute switch for every activity on every server, kept on this device.
 * It is separate from the app sound volume, voice playback and member volumes.
 */
export interface GameAudioSettings {
  /** 0-100 percent. */
  volume: number;
  muted: boolean;
}

export const gameVolumeRange = { min: 0, max: 100, default: 40 } as const;
const storageKey = "korero:game-audio";

export const defaultGameAudio = (): GameAudioSettings => ({ volume: gameVolumeRange.default, muted: false });

export function clampGameVolume(value: number) {
  return Number.isFinite(value) ? Math.min(gameVolumeRange.max, Math.max(gameVolumeRange.min, Math.round(value))) : gameVolumeRange.default;
}

export function readGameAudio(storage: Pick<Storage, "getItem"> = localStorage): GameAudioSettings {
  try {
    const saved = JSON.parse(storage.getItem(storageKey) ?? "null") as Partial<GameAudioSettings> | null;
    if (!saved || typeof saved !== "object") return defaultGameAudio();
    return {
      volume: typeof saved.volume === "number" ? clampGameVolume(saved.volume) : gameVolumeRange.default,
      muted: saved.muted === true,
    };
  } catch {
    return defaultGameAudio();
  }
}

export function saveGameAudio(value: GameAudioSettings, storage: Pick<Storage, "setItem"> = localStorage) {
  try {
    storage.setItem(storageKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

/** The output gain for a setting. Squaring follows loudness perception, so the slider feels even across its range. */
export function gameGain({ volume, muted }: GameAudioSettings) {
  return muted ? 0 : (clampGameVolume(volume) / 100) ** 2;
}
