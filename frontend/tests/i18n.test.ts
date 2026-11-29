import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import en from "../src/lib/i18n/locales/en.json";

const source = join(import.meta.dir, "../src");
const pluralSuffixes = ["_zero", "_one", "_two", "_few", "_many", "_other"];

function files(directory: string): string[] {
  return readdirSync(directory).flatMap((name) => {
    const path = join(directory, name);
    if (statSync(path).isDirectory()) return name === "ui" ? [] : files(path);
    return /\.(svelte|ts)$/.test(name) ? [path] : [];
  });
}

function lookup(key: string) {
  let node: unknown = en;
  const parts = key.split(".");
  const last = parts.pop()!;
  for (const part of parts) {
    if (!node || typeof node !== "object") return undefined;
    node = (node as Record<string, unknown>)[part];
  }
  if (!node || typeof node !== "object") return undefined;
  const leaves = node as Record<string, unknown>;
  return leaves[last] ?? pluralSuffixes.map((suffix) => leaves[last + suffix]).find((value) => value !== undefined);
}

describe("English translations", () => {
  test("every literal translation key used in the frontend exists", () => {
    // Direct calls such as $_("a.b") or t("a.b"), plus keys stored in label tables (label: "a.b").
    const usage = /(?:\$_|\bt)\(\s*"([a-zA-Z][\w]*(?:\.[\w]+)+)"|\b(?:label|description): "([a-zA-Z][\w]*(?:\.[\w]+)+)"/g;
    const missing = new Set<string>();
    for (const file of files(source)) {
      for (const match of readFileSync(file, "utf8").matchAll(usage)) {
        const key = match[1] ?? match[2];
        if (typeof lookup(key) !== "string") missing.add(`${key} (${file.slice(source.length + 1)})`);
      }
    }
    expect([...missing]).toEqual([]);
  });
});
