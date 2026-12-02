import type { GameAudioBus } from "./engine";

/**
 * A light handle on the game audio service for code outside the board, so Tone.js game audio loads only once
 * activities are used.
 */
let notices: Promise<GameAudioBus> | undefined;

export const gameAudio = {
  /** Starts audio from a user gesture, such as pressing Start or Ready. */
  unlock() {
    void import("./tone-backend").then(({ gameAudio: audio }) => audio.unlock()).catch(() => {});
  },
  /** Plays a shared game sound while no board is open, such as a turn chime heard from chat. */
  notify(sound: "turn") {
    notices ??= Promise.all([import("./tone-backend"), import("./shared-sounds")])
      .then(([{ gameAudio: audio }, { soundBank }]) => audio.createBus(soundBank()));
    void notices.then((bus) => bus.play(sound)).catch(() => {});
  },
};
