import { fail } from "../../security/errors";

export function record(input: unknown): Record<string, unknown> {
  if (!input || typeof input !== "object" || Array.isArray(input)) fail("INVALID_REQUEST");
  return input as Record<string, unknown>;
}

export function number(input: unknown, min: number, max: number) {
  if (typeof input !== "number" || !Number.isFinite(input) || input < min || input > max) fail("INVALID_REQUEST");
  return input;
}

export function integer(input: unknown, min: number, max: number) {
  const value = number(input, min, max);
  if (!Number.isInteger(value)) fail("INVALID_REQUEST");
  return value;
}

export function choice<const T extends string>(input: unknown, options: readonly T[]): T {
  if (typeof input !== "string" || !options.includes(input as T)) fail("INVALID_REQUEST");
  return input as T;
}
