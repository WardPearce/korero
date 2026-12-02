import { typingExpiryMs, type TypingEntry } from "korero-chat/source";

export type TypingTarget = { channelId: string } | { accountId: string };

/** The names of accounts typing in the target conversation, oldest ping first. Direct pings carry no `channelId`. */
export function activeTypers(entries: readonly TypingEntry[] | undefined, target: TypingTarget, now: number): string[] {
  return (entries ?? [])
    .filter((entry) => now - entry.at <= typingExpiryMs &&
      ("channelId" in target ? entry.channelId === target.channelId : entry.channelId === undefined && entry.accountId === target.accountId))
    .sort((a, b) => a.at - b.at)
    .map(({ displayName }) => displayName);
}

/** "Alice is typing…", "Alice and Bob are typing…" or "Several people are typing…"; empty when nobody is. */
export function typingLabel(names: readonly string[], translate: (key: string, values?: Record<string, string>) => string) {
  if (!names.length) return "";
  if (names.length === 1) return translate("chat.typing.one", { name: names[0] });
  if (names.length === 2) return translate("chat.typing.two", { first: names[0], second: names[1] });
  return translate("chat.typing.several");
}

/** Wraps `send` so it runs at most once per `intervalMs`. */
export function createTypingThrottle(send: () => void, intervalMs = 3000, now = () => Date.now()) {
  let last = -Infinity;
  return () => {
    const time = now();
    if (time - last < intervalMs) return;
    last = time;
    send();
  };
}

/** Whether a draft change should announce typing: never while editing a sent message or for a blank draft. */
export function shouldPing(text: string, editing: boolean) {
  return !editing && text.trim().length > 0;
}
