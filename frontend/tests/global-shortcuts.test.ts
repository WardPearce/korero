import { expect, test } from "bun:test";

// Loaded by path so the type check leaves the untyped Electron main process alone.
const source = "../electron/shortcuts.mjs";
const { parse, ShortcutTracker } = await import(source);

const tracker = (...shortcuts: string[]) => {
  const instance = new ShortcutTracker();
  instance.set(new Map(shortcuts.map((shortcut) => [shortcut, parse(shortcut)])));
  return (...held: string[]) => instance.update(new Set(held));
};

test("accepts one key, a lone left or right modifier, or up to two modifiers plus one key", () => {
  for (const shortcut of ["KeyL", "ControlRight", "Mouse4", "Control+Shift+KeyL", "Alt+Mouse5", "F24", "Enter"]) {
    expect(() => parse(shortcut)).not.toThrow();
  }
  for (const shortcut of ["Control", "Control+Alt+Shift+KeyL", "KeyA+KeyB", "Control+ShiftLeft", "Control+Control+KeyL", "Hyper+KeyL", ""]) {
    expect(() => parse(shortcut)).toThrow();
  }
});

test("presses when every key is held and releases when any of them lifts", () => {
  const update = tracker("Control+Shift+KeyL");
  expect(update("ControlLeft")).toEqual([]);
  expect(update("ControlLeft", "ShiftRight")).toEqual([]);
  expect(update("ControlLeft", "ShiftRight", "KeyL")).toEqual([{ shortcut: "Control+Shift+KeyL", pressed: true }]);
  // Extra keys once pressed don't release it.
  expect(update("ControlLeft", "ShiftRight", "KeyL", "AltLeft")).toEqual([]);
  expect(update("ControlLeft", "KeyL", "AltLeft")).toEqual([{ shortcut: "Control+Shift+KeyL", pressed: false }]);
});

test("ignores a key pressed with other modifiers held", () => {
  const update = tracker("KeyV");
  expect(update("ShiftLeft", "KeyV")).toEqual([]);
  expect(update("KeyV")).toEqual([]);
  expect(update()).toEqual([]);
  expect(update("KeyV")).toEqual([{ shortcut: "KeyV", pressed: true }]);
});

test("tells left and right modifiers apart when one is the whole shortcut", () => {
  const update = tracker("ControlRight", "Mouse4");
  expect(update("ControlLeft")).toEqual([]);
  expect(update()).toEqual([]);
  expect(update("ControlRight")).toEqual([{ shortcut: "ControlRight", pressed: true }]);
  expect(update("ControlRight", "Mouse4")).toEqual([]);
  expect(update("Mouse4")).toEqual([{ shortcut: "ControlRight", pressed: false }]);
  expect(update()).toEqual([]);
  expect(update("Mouse4")).toEqual([{ shortcut: "Mouse4", pressed: true }]);
});

test("releases a held shortcut when it stops being listened for", () => {
  const instance = new ShortcutTracker();
  instance.set(new Map([["F8", parse("F8")]]));
  instance.update(new Set(["F8"]));
  expect(instance.set(new Map())).toEqual([{ shortcut: "F8", pressed: false }]);
});
