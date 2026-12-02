/**
 * Backgammon movement rules, independent of the activity framework.
 *
 * The board is 24 points indexed 0-23. Side 0 moves from high indices to low and bears off below index 0;
 * its home board is indices 0-5 (points 1-6 from its own view). Side 1 moves from low to high and bears off
 * above index 23; its home board is indices 18-23. `points[i]` is positive for side 0's checkers and negative
 * for side 1's.
 *
 * Legal play follows the standard rules: a checker on the bar must enter before any other move, a point held
 * by two or more opposing checkers is blocked, a single opposing checker is hit, and bearing off needs every
 * checker in the home board. A player must use as many dice as possible, and when only one of two different
 * dice can be used, the higher one if it can be played. Legality is judged over complete dice sequences, never
 * one checker move in isolation.
 */

export type Side = 0 | 1;
export type From = number | "bar";
export type To = number | "off";

export interface Position {
  points: number[];
  bar: [number, number];
  off: [number, number];
}

export interface Step { from: From; to: To; die: number; hit: boolean }

export const checkersPerSide = 15;

/** Standard starting position: each side has 2 on its 24-point, 5 on its 13-point, 3 on its 8-point and 5 on its 6-point. */
export function startingPosition(): Position {
  const points = Array<number>(24).fill(0);
  points[23] = 2; points[12] = 5; points[7] = 3; points[5] = 5;
  points[0] = -2; points[11] = -5; points[16] = -3; points[18] = -5;
  return { points, bar: [0, 0], off: [0, 0] };
}

export const other = (side: Side): Side => (1 - side) as Side;
const owns = (position: Position, side: Side, index: number) => side === 0 ? position.points[index]! > 0 : position.points[index]! < 0;
const count = (position: Position, index: number) => Math.abs(position.points[index]!);
const inHome = (side: Side, index: number) => side === 0 ? index <= 5 : index >= 18;
/** How far a checker on `index` is from bearing off: its point number from the owner's view. */
export const distance = (side: Side, index: number) => side === 0 ? index + 1 : 24 - index;

/** Pips each side still needs to bear everything off. */
export function pipCount(position: Position, side: Side) {
  let total = position.bar[side] * 25;
  for (let index = 0; index < 24; index++) if (owns(position, side, index)) total += count(position, index) * distance(side, index);
  return total;
}

function allHome(position: Position, side: Side) {
  if (position.bar[side]) return false;
  for (let index = 0; index < 24; index++) if (owns(position, side, index) && !inHome(side, index)) return false;
  return true;
}

function landing(position: Position, side: Side, target: number) {
  const occupied = position.points[target]!;
  if (occupied === 0 || owns(position, side, target)) return { open: true, hit: false };
  return count(position, target) === 1 ? { open: true, hit: true } : { open: false, hit: false };
}

/** Every single-checker move one die allows from `position`, ignoring what the other dice could do. */
export function singleSteps(position: Position, side: Side, die: number): Step[] {
  const direction = side === 0 ? -1 : 1;
  if (position.bar[side]) {
    const target = side === 0 ? 24 - die : die - 1;
    const { open, hit } = landing(position, side, target);
    return open ? [{ from: "bar", to: target, die, hit }] : [];
  }
  const steps: Step[] = [];
  const bearing = allHome(position, side);
  for (let index = 0; index < 24; index++) {
    if (!owns(position, side, index)) continue;
    const target = index + direction * die;
    if (target >= 0 && target <= 23) {
      const { open, hit } = landing(position, side, target);
      if (open) steps.push({ from: index, to: target, die, hit });
    } else if (bearing) {
      const needed = distance(side, index);
      // A higher die bears off from the farthest point only when no checker sits farther back.
      if (die === needed || (die > needed && !hasFartherChecker(position, side, index))) steps.push({ from: index, to: "off", die, hit: false });
    }
  }
  return steps;
}

function hasFartherChecker(position: Position, side: Side, index: number) {
  const needed = distance(side, index);
  for (let other = 0; other < 24; other++) if (owns(position, side, other) && distance(side, other) > needed) return true;
  return false;
}

export function applyStep(position: Position, side: Side, step: Step): Position {
  const points = [...position.points];
  const bar: [number, number] = [...position.bar];
  const off: [number, number] = [...position.off];
  const unit = side === 0 ? 1 : -1;
  if (step.from === "bar") bar[side]--;
  else points[step.from] = points[step.from]! - unit;
  if (step.to === "off") off[side]++;
  else {
    if (step.hit) {
      points[step.to] = 0;
      bar[other(side)]++;
    }
    points[step.to] = points[step.to]! + unit;
  }
  return { points, bar, off };
}

const positionKey = (position: Position, dice: readonly number[]) =>
  `${position.points.join(",")}|${position.bar.join(",")}|${position.off.join(",")}|${[...dice].sort().join("")}`;

function withoutOne(dice: readonly number[], die: number) {
  const rest = [...dice];
  rest.splice(rest.indexOf(die), 1);
  return rest;
}

/** The most dice that can still be played from `position`. Memoised, since different orders reach the same positions. */
function mostPlayable(position: Position, side: Side, dice: readonly number[], memo: Map<string, number>): number {
  if (!dice.length || position.off[side] === checkersPerSide) return 0;
  const key = positionKey(position, dice);
  const known = memo.get(key);
  if (known !== undefined) return known;
  let best = 0;
  for (const die of new Set(dice)) {
    for (const step of singleSteps(position, side, die)) {
      best = Math.max(best, 1 + mostPlayable(applyStep(position, side, step), side, withoutOne(dice, die), memo));
      if (best === dice.length) break;
    }
    if (best === dice.length) break;
  }
  memo.set(key, best);
  return best;
}

/**
 * The checker moves that may be played next with the `remaining` dice: each starts a sequence using as many dice
 * as possible. `rolled` is the turn's two dice, for the rule that the higher die must be played when only one can be.
 */
export function legalSteps(position: Position, side: Side, remaining: readonly number[], rolled: readonly number[]): Step[] {
  const memo = new Map<string, number>();
  const target = mostPlayable(position, side, remaining, memo);
  if (!target) return [];
  const steps: Step[] = [];
  for (const die of new Set(remaining)) {
    for (const step of singleSteps(position, side, die)) {
      if (1 + mostPlayable(applyStep(position, side, step), side, withoutOne(remaining, die), memo) === target) steps.push(step);
    }
  }
  const [first, second] = rolled;
  const fresh = remaining.length === 2 && first !== second;
  if (fresh && target === 1) {
    const higher = Math.max(first!, second!);
    if (steps.some(({ die }) => die === higher)) return steps.filter(({ die }) => die === higher);
  }
  return steps;
}

/** The dice a roll gives: four moves for doubles. */
export const diceToPlay = (rolled: readonly [number, number]) => rolled[0] === rolled[1] ? [rolled[0], rolled[0], rolled[0], rolled[0]] : [...rolled];

/** How many points the winner of a finished game scores before the cube: 1 single, 2 gammon, 3 backgammon. */
export function gameMultiplier(position: Position, winner: Side) {
  const loser = other(winner);
  if (position.off[loser] > 0) return 1;
  if (position.bar[loser]) return 3;
  for (let index = 0; index < 24; index++) if (owns(position, loser, index) && inHome(winner, index)) return 3;
  return 2;
}
