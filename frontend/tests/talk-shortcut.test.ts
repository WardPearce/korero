import { expect, test } from "bun:test";
import { globalAccelerator, shortcutFromEvent, talkShortcutLabel, type TalkShortcut } from "../src/lib/media/talk-shortcut";

const key = (code: string, modifiers: Partial<KeyboardEventInit> = {}) =>
  ({ code, altKey: false, ctrlKey: false, shiftKey: false, metaKey: false, isComposing: false, ...modifiers }) as KeyboardEvent;

test("records punctuation, numpad, navigation and lock keys", () => {
  for (const code of ["Period", "Comma", "Backquote", "Numpad5", "NumpadAdd", "Insert", "ArrowUp", "CapsLock", "ScrollLock"]) {
    expect(shortcutFromEvent(key(code))?.code).toBe(code);
  }
  expect(shortcutFromEvent(key("ShiftLeft"))).toBeUndefined();
  expect(shortcutFromEvent(key("Escape"))).toBeUndefined();
});

test("grabs non-typing keys system-wide without a modifier", () => {
  const plain = (code: string): TalkShortcut => ({ code, alt: false, ctrl: false, shift: false, meta: false });
  expect(globalAccelerator(plain("CapsLock"))).toBe("CapsLock");
  expect(globalAccelerator(plain("F13"))).toBe("F13");
  expect(globalAccelerator(plain("Period"))).toBeNull();
  expect(globalAccelerator(plain("Delete"))).toBeNull();
  expect(globalAccelerator({ ...plain("Period"), ctrl: true })).toBe("Control+Period");
  expect(talkShortcutLabel({ ...plain("Period"), ctrl: true })).toBe("Ctrl + .");
  expect(talkShortcutLabel(plain("CapsLock"))).toBe("Caps Lock");
});
