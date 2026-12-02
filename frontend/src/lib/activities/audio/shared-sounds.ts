import type { SharedSound, SoundBank, SoundRecipe } from "./types";

/**
 * Default game sounds. They are short, quiet and in C major like the app's own cues, so they sit under a voice call
 * without competing with it. Games override any of them in their own bank.
 */
export const sharedSounds: Record<SharedSound, SoundRecipe> = {
  select: (kit) => kit.tone("G5", 0.05, 0, 0.25),
  move: (kit) => kit.wood("C4", 0.08, 0, 0.55),
  capture: (kit) => {
    kit.wood("A3", 0.09, 0, 0.7);
    kit.wood("E3", 0.12, 0.05, 0.55);
  },
  dice: (kit) => {
    kit.noise(0.07, 0, { frequency: 2600, q: 2.2, velocity: 0.35 });
    kit.noise(0.06, 0.09, { frequency: 3200, q: 2.6, velocity: 0.3 });
    kit.noise(0.05, 0.17, { frequency: 2200, q: 2.4, velocity: 0.25 });
    kit.wood("G4", 0.05, 0.24, 0.35);
  },
  invalid: (kit) => {
    kit.tone("E4", 0.06, 0, 0.3);
    kit.tone("C4", 0.09, 0.07, 0.3);
  },
  turn: (kit) => {
    kit.bell("E5", 0.16, 0, 0.22);
    kit.bell("G5", 0.22, 0.08, 0.2);
  },
  countdown: (kit) => kit.tone("A5", 0.05, 0, 0.3),
  victory: (kit) => {
    kit.bell("C5", 0.2, 0, 0.3);
    kit.bell("E5", 0.2, 0.1, 0.3);
    kit.bell("G5", 0.2, 0.2, 0.3);
    kit.bell("C6", 0.5, 0.3, 0.32);
  },
  defeat: (kit) => {
    kit.bell("E5", 0.22, 0, 0.25);
    kit.bell("C5", 0.22, 0.12, 0.25);
    kit.bell("A4", 0.45, 0.24, 0.25);
  },
  draw: (kit) => {
    kit.bell("D5", 0.25, 0, 0.25);
    kit.bell("D5", 0.4, 0.16, 0.22);
  },
  gameStart: (kit) => {
    kit.tone("C5", 0.08, 0, 0.3);
    kit.tone("G5", 0.12, 0.08, 0.3);
  },
  gameEnd: (kit) => {
    kit.tone("G5", 0.08, 0, 0.28);
    kit.tone("C5", 0.16, 0.08, 0.28);
  },
};

/** A game's bank layered over the shared sounds. */
export function soundBank(overrides: SoundBank = {}): SoundBank {
  return { ...sharedSounds, ...overrides };
}
