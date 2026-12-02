import { afterEach, expect, test } from "bun:test";
import { activeTypers, createTypingThrottle, shouldPing, typingLabel } from "../src/lib/chat/typing";
import { readChatDisplay } from "../src/lib/chat/chat-display";
import en from "../src/lib/i18n/locales/en.json";

const now = 100_000;
const entries = [
  { channelId: "lounge", accountId: "bob", displayName: "Bob", at: now - 2000 },
  { channelId: "lounge", accountId: "alice", displayName: "Alice", at: now - 4000 },
  { channelId: "lounge", accountId: "old", displayName: "Old", at: now - 6001 },
  { channelId: "other", accountId: "carol", displayName: "Carol", at: now },
  { accountId: "dave", displayName: "Dave", at: now },
];

test("activeTypers keeps fresh entries for the target, oldest first", () => {
  expect(activeTypers(entries, { channelId: "lounge" }, now)).toEqual(["Alice", "Bob"]);
  expect(activeTypers(entries, { channelId: "missing" }, now)).toEqual([]);
  expect(activeTypers(undefined, { channelId: "lounge" }, now)).toEqual([]);
});

test("activeTypers matches direct entries only by the partner without a channel", () => {
  expect(activeTypers(entries, { accountId: "dave" }, now)).toEqual(["Dave"]);
  expect(activeTypers(entries, { accountId: "carol" }, now)).toEqual([]);
});

test("typingLabel words one, two and several typers", () => {
  const typing = en.chat.typing;
  const translate = (key: string, values?: Record<string, string>) => {
    const template = typing[key.split(".").at(-1) as keyof typeof typing];
    return template.replace(/\{\{(\w+)\}\}/g, (_, name: string) => values?.[name] ?? "");
  };
  expect(typingLabel([], translate)).toBe("");
  expect(typingLabel(["Alice"], translate)).toBe("Alice is typing…");
  expect(typingLabel(["Alice", "Bob"], translate)).toBe("Alice and Bob are typing…");
  expect(typingLabel(["Alice", "Bob", "Carol"], translate)).toBe("Several people are typing…");
});

test("createTypingThrottle sends at most once per interval", () => {
  let clock = 0;
  let sent = 0;
  const ping = createTypingThrottle(() => { sent++; }, 3000, () => clock);
  ping();
  clock = 1000; ping();
  clock = 2999; ping();
  expect(sent).toBe(1);
  clock = 3000; ping();
  expect(sent).toBe(2);
});

test("shouldPing only for a non-empty new draft", () => {
  expect(shouldPing("  ", false)).toBe(false);
  expect(shouldPing("hi", true)).toBe(false);
  expect(shouldPing("hi", false)).toBe(true);
});

const original = globalThis.localStorage;
afterEach(() => { globalThis.localStorage = original; });

function stubStorage(saved?: unknown) {
  const items = new Map<string, string>();
  if (saved !== undefined) items.set("korero:chat-display", JSON.stringify(saved));
  globalThis.localStorage = { getItem: (key: string) => items.get(key) ?? null, setItem: (key: string, value: string) => { items.set(key, value); } } as Storage;
}

test("sending typing indicators is on by default and can be turned off", () => {
  stubStorage();
  expect(readChatDisplay().sendTypingIndicators).toBe(true);
  stubStorage({ sendTypingIndicators: false });
  expect(readChatDisplay().sendTypingIndicators).toBe(false);
});
