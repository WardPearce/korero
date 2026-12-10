/**
 * A shortcut is one key, mouse side button or left/right modifier on its own, or up to two modifiers (either
 * side) plus one key: DOM codes such as ["Control", "Shift", "KeyL"], ["KeyV"], ["ControlRight"] or ["Mouse4"].
 * Keep in sync with electron/shortcuts.mjs, which listens for these system-wide.
 */
export interface TalkShortcut { keys: readonly string[] }

export type ShortcutEvent = KeyboardEvent | MouseEvent;

const modifiers = ["Control", "Alt", "Shift", "Meta"] as const;
type Modifier = (typeof modifiers)[number];
const sideModifier = /^(Control|Alt|Shift|Meta)(Left|Right)$/;
const supportedKey = new RegExp("^(?:Key[A-Z]|Digit[0-9]|Numpad[0-9]|F(?:[1-9]|1[0-9]|2[0-4])|Space|Escape|Enter|" +
  "Backspace|Tab|Minus|Equal|Bracket(?:Left|Right)|Backslash|IntlBackslash|Semicolon|Quote|Backquote|Comma|Period|" +
  "Slash|Numpad(?:Decimal|Add|Subtract|Multiply|Divide|Enter)|Insert|Delete|Home|End|Page(?:Up|Down)|" +
  "Arrow(?:Up|Down|Left|Right)|CapsLock|NumLock|ScrollLock|Pause|PrintScreen|ContextMenu|Mouse[45])$");
/** Keys that neither type text nor move the caret. */
const quietKey = /^(?:F\d+|Escape|Insert|CapsLock|NumLock|ScrollLock|Pause|PrintScreen|ContextMenu|Mouse[45]|(?:Control|Alt|Shift|Meta)(?:Left|Right))$/;
const maxKeys = 3;

const modifierLabels: Record<Modifier, string> = { Control: "Ctrl", Alt: "Alt", Shift: "Shift", Meta: "Super" };
const keyLabels: Record<string, string> = {
  Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\", IntlBackslash: "\\", Semicolon: ";",
  Quote: "'", Backquote: "`", Comma: ",", Period: ".", Slash: "/", NumpadDecimal: "Num .", NumpadAdd: "Num +",
  NumpadSubtract: "Num -", NumpadMultiply: "Num *", NumpadDivide: "Num /", NumpadEnter: "Num Enter",
  PageUp: "Page Up", PageDown: "Page Down", ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right",
  CapsLock: "Caps Lock", NumLock: "Num Lock", ScrollLock: "Scroll Lock", PrintScreen: "Print Screen",
  ContextMenu: "Menu", Escape: "Esc", Mouse4: "Mouse 4", Mouse5: "Mouse 5",
};

function keyLabel(code: string) {
  const side = sideModifier.exec(code);
  if (side) return `${side[2]} ${modifierLabels[side[1] as Modifier]}`;
  if (code in modifierLabels) return modifierLabels[code as Modifier];
  return keyLabels[code] ?? code.replace(/^(?:Key|Digit)/, "").replace(/^Numpad/, "Num ");
}

export function isModifierCode(code: string) {
  return sideModifier.test(code);
}

/** The modifier a left or right modifier key belongs to. */
function familyOf(code: string) {
  return sideModifier.exec(code)?.[1] as Modifier | undefined;
}

function heldModifiers(event: ShortcutEvent): Record<Modifier, boolean> {
  return { Control: event.ctrlKey, Alt: event.altKey, Shift: event.shiftKey, Meta: event.metaKey };
}

/** The key or mouse side button behind an event. */
export function eventCode(event: ShortcutEvent) {
  if ("code" in event) return event.code;
  return event.button === 3 ? "Mouse4" : event.button === 4 ? "Mouse5" : "";
}

/** Reads a stored shortcut, including the older `{ code, ctrl, alt, shift, meta }` form. */
export function normalizeShortcut(value: unknown): TalkShortcut | undefined {
  if (!value || typeof value !== "object") return;
  let keys: unknown;
  if ("keys" in value) keys = value.keys;
  else if ("code" in value) {
    const legacy = value as { code: unknown; ctrl?: unknown; alt?: unknown; shift?: unknown; meta?: unknown };
    keys = [legacy.ctrl && "Control", legacy.alt && "Alt", legacy.shift && "Shift", legacy.meta && "Meta", legacy.code]
      .filter(Boolean);
  }
  if (!Array.isArray(keys) || !keys.length || keys.length > maxKeys || !keys.every((key) => typeof key === "string")) return;
  const key = keys.at(-1) as string;
  const parts = keys.slice(0, -1) as string[];
  if (!supportedKey.test(key) && !isModifierCode(key)) return;
  if (parts.length && isModifierCode(key)) return;
  if (new Set(parts).size !== parts.length || !parts.every((part) => (modifiers as readonly string[]).includes(part))) return;
  return { keys: [...modifiers.filter((modifier) => parts.includes(modifier)), key] };
}

/**
 * The shortcut for a key or mouse side button pressed with the modifiers held, or undefined when the key cannot be
 * bound or the combination has more than three keys. A modifier on its own is recorded on release, by the caller.
 */
export function shortcutFromEvent(event: ShortcutEvent): TalkShortcut | undefined {
  const code = eventCode(event);
  if (!supportedKey.test(code) || ("isComposing" in event && event.isComposing)) return;
  const held = heldModifiers(event);
  return normalizeShortcut({ keys: [...modifiers.filter((modifier) => held[modifier]), code] });
}

/** Whether an event presses a shortcut: its key goes down with exactly the shortcut's modifiers held. */
export function matchesTalkShortcut(event: ShortcutEvent, shortcut: TalkShortcut) {
  const key = shortcut.keys.at(-1);
  if (!key || eventCode(event) !== key) return false;
  const own = familyOf(key);
  const held = heldModifiers(event);
  return modifiers.every((modifier) => modifier === own || held[modifier] === shortcut.keys.includes(modifier));
}

export function sameShortcut(candidate: TalkShortcut, shortcut: TalkShortcut) {
  return candidate.keys.length === shortcut.keys.length && candidate.keys.every((key, index) => key === shortcut.keys[index]);
}

/** Whether an event lets go of one of a shortcut's keys. */
export function releasesTalkShortcut(event: ShortcutEvent, shortcut: TalkShortcut) {
  const code = eventCode(event);
  return Boolean(code) && shortcut.keys.some((key) => key === code || key === familyOf(code));
}

export function talkShortcutLabel(shortcut: TalkShortcut) {
  return shortcut.keys.map(keyLabel).join(" + ");
}

/** The string the desktop app listens for system-wide. */
export function globalAccelerator(shortcut: TalkShortcut) {
  return shortcut.keys.join("+");
}

/** Whether a shortcut is something that also types text or edits, such as a plain or shifted letter. */
function typesText(shortcut: TalkShortcut) {
  const key = shortcut.keys.at(-1) ?? "";
  return !quietKey.test(key) && !shortcut.keys.some((part) => part === "Control" || part === "Alt" || part === "Meta");
}

export function isTypingTalkShortcut(event: ShortcutEvent, shortcut: TalkShortcut) {
  return typesText(shortcut) &&
    event.target instanceof Element && Boolean(event.target.closest("input, textarea, select, [contenteditable='true']"));
}
