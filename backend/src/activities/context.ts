import type { GameContext, GameEvent } from "./types";

/** A uniformly distributed integer in `[min, max]` from `crypto.getRandomValues`, rejecting samples that would bias the result. */
export function secureRandomInt(min: number, max: number) {
  if (!Number.isSafeInteger(min) || !Number.isSafeInteger(max) || max < min || max - min >= 2 ** 32) throw new RangeError("Invalid range");
  const range = max - min + 1;
  // The largest multiple of `range` that fits in 32 bits; samples at or above it would favour low values.
  const limit = Math.floor(2 ** 32 / range) * range;
  const sample = new Uint32Array(1);
  do crypto.getRandomValues(sample);
  while (sample[0]! >= limit);
  return min + (sample[0]! % range);
}

export type RandomSource = (min: number, max: number) => number;

/** A context for one transition. The framework reads `events` afterwards. */
export function createContext(now: number, random: RandomSource = secureRandomInt): GameContext & { readonly events: GameEvent[] } {
  const events: GameEvent[] = [];
  return {
    now,
    events,
    randomInt: (min, max) => random(min, max),
    emit(event) {
      // A runaway game cannot flood clients with events, or their sound and animation queues.
      if (events.length < 64) events.push(event);
    },
  };
}
