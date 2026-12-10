import { expect, test } from "bun:test";
import {
  globalAccelerator, matchesTalkShortcut, normalizeShortcut, releasesTalkShortcut, shortcutFromEvent, talkShortcutLabel,
} from "../src/lib/media/talk-shortcut";

const key = (code: string, modifiers: Partial<KeyboardEventInit> = {}) =>
  ({ code, altKey: false, ctrlKey: false, shiftKey: false, metaKey: false, isComposing: false, ...modifiers }) as KeyboardEvent;
const mouse = (button: number, modifiers: Partial<MouseEventInit> = {}) =>
  ({ button, altKey: false, ctrlKey: false, shiftKey: false, metaKey: false, ...modifiers }) as MouseEvent;

test("records any key on its own, including ones that type text", () => {
  for (const code of ["KeyL", "Period", "Backquote", "Numpad5", "NumpadAdd", "Insert", "ArrowUp", "CapsLock", "Enter", "Pause", "F13"]) {
    expect(shortcutFromEvent(key(code))?.keys).toEqual([code]);
  }
  // Modifiers on their own are recorded on release by the recorder.
  expect(shortcutFromEvent(key("ShiftLeft", { shiftKey: true }))).toBeUndefined();
  expect(shortcutFromEvent(key("Unidentified"))).toBeUndefined();
});

test("records up to three keys: modifiers plus one key", () => {
  expect(shortcutFromEvent(key("KeyL", { shiftKey: true, ctrlKey: true }))?.keys).toEqual(["Control", "Shift", "KeyL"]);
  expect(shortcutFromEvent(key("KeyL", { shiftKey: true, ctrlKey: true, altKey: true }))).toBeUndefined();
  expect(normalizeShortcut({ keys: ["KeyA", "KeyB"] })).toBeUndefined();
  expect(normalizeShortcut({ keys: ["Control", "ShiftLeft"] })).toBeUndefined();
  expect(normalizeShortcut({ keys: ["ControlRight"] })?.keys).toEqual(["ControlRight"]);
  expect(normalizeShortcut({ keys: ["Shift", "Control", "KeyL"] })?.keys).toEqual(["Control", "Shift", "KeyL"]);
});

test("records mouse side buttons", () => {
  expect(shortcutFromEvent(mouse(3))?.keys).toEqual(["Mouse4"]);
  expect(shortcutFromEvent(mouse(4, { ctrlKey: true }))?.keys).toEqual(["Control", "Mouse5"]);
  expect(shortcutFromEvent(mouse(0))).toBeUndefined();
  expect(matchesTalkShortcut(mouse(3), { keys: ["Mouse4"] })).toBe(true);
  expect(releasesTalkShortcut(mouse(3), { keys: ["Mouse4"] })).toBe(true);
});

test("reads shortcuts saved in the older format", () => {
  expect(normalizeShortcut({ code: "KeyV", alt: true, ctrl: false, shift: false, meta: false })?.keys).toEqual(["Alt", "KeyV"]);
  expect(normalizeShortcut({ code: "F8", alt: false, ctrl: false, shift: false, meta: false })?.keys).toEqual(["F8"]);
  expect(normalizeShortcut({ code: "KeyV", alt: true, ctrl: true, shift: true, meta: false })).toBeUndefined();
  expect(normalizeShortcut(null)).toBeUndefined();
});

test("matches exactly the shortcut's modifiers, and a lone modifier by side", () => {
  const combo = { keys: ["Control", "Shift", "KeyL"] };
  expect(matchesTalkShortcut(key("KeyL", { ctrlKey: true, shiftKey: true }), combo)).toBe(true);
  expect(matchesTalkShortcut(key("KeyL", { ctrlKey: true }), combo)).toBe(false);
  expect(matchesTalkShortcut(key("KeyL", { ctrlKey: true, shiftKey: true, altKey: true }), combo)).toBe(false);
  expect(releasesTalkShortcut(key("ShiftRight"), combo)).toBe(true);
  expect(releasesTalkShortcut(key("KeyK"), combo)).toBe(false);

  const right = { keys: ["ControlRight"] };
  expect(matchesTalkShortcut(key("ControlRight", { ctrlKey: true }), right)).toBe(true);
  expect(matchesTalkShortcut(key("ControlLeft", { ctrlKey: true }), right)).toBe(false);
  expect(matchesTalkShortcut(key("ControlRight", { ctrlKey: true, shiftKey: true }), right)).toBe(false);

  expect(matchesTalkShortcut(key("KeyV"), { keys: ["KeyV"] })).toBe(true);
  expect(matchesTalkShortcut(key("KeyV", { shiftKey: true }), { keys: ["KeyV"] })).toBe(false);
});

test("labels and system-wide accelerators", () => {
  expect(talkShortcutLabel({ keys: ["Control", "Period"] })).toBe("Ctrl + .");
  expect(talkShortcutLabel({ keys: ["CapsLock"] })).toBe("Caps Lock");
  expect(talkShortcutLabel({ keys: ["ControlRight"] })).toBe("Right Ctrl");
  expect(talkShortcutLabel({ keys: ["Meta", "Mouse4"] })).toBe("Super + Mouse 4");
  expect(globalAccelerator({ keys: ["KeyV"] })).toBe("KeyV");
  expect(globalAccelerator({ keys: ["Control", "Shift", "KeyL"] })).toBe("Control+Shift+KeyL");
});
