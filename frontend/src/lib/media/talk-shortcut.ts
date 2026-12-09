export interface TalkShortcut {
  code: string;
  alt: boolean;
  ctrl: boolean;
  shift: boolean;
  meta: boolean;
}

// Keep in sync with the key table in electron/shortcuts.mjs, which grabs these system-wide.
const supportedCode = new RegExp("^(?:Key[A-Z]|Digit[0-9]|Numpad[0-9]|F(?:[1-9]|1[0-9]|2[0-4])|Space|" +
  "Minus|Equal|Bracket(?:Left|Right)|Backslash|Semicolon|Quote|Backquote|Comma|Period|Slash|" +
  "Numpad(?:Decimal|Add|Subtract|Multiply|Divide)|Insert|Delete|Home|End|Page(?:Up|Down)|" +
  "Arrow(?:Up|Down|Left|Right)|CapsLock|ScrollLock)$");
/** Keys that neither type text nor move the caret, so they can be used without a modifier. */
const standaloneCode = /^(?:F(?:[1-9]|1[0-9]|2[0-4])|Insert|CapsLock|ScrollLock)$/;

const keyLabels: Record<string, string> = {
  Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'",
  Backquote: "`", Comma: ",", Period: ".", Slash: "/", NumpadDecimal: "Num .", NumpadAdd: "Num +",
  NumpadSubtract: "Num -", NumpadMultiply: "Num *", NumpadDivide: "Num /", PageUp: "Page Up",
  PageDown: "Page Down", ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right",
  CapsLock: "Caps Lock", ScrollLock: "Scroll Lock",
};

function keyLabel(code: string) {
  return keyLabels[code] ?? code.replace(/^(?:Key|Digit)/, "").replace(/^Numpad/, "Num ");
}

/** Whether a shortcut is a plain key that types text or edits, rather than a dedicated shortcut. */
function typesText(shortcut: TalkShortcut) {
  return !shortcut.alt && !shortcut.ctrl && !shortcut.meta && !standaloneCode.test(shortcut.code);
}

export function shortcutFromEvent(event: KeyboardEvent): TalkShortcut | undefined {
  if (!supportedCode.test(event.code) || event.isComposing) return;
  return { code: event.code, alt: event.altKey, ctrl: event.ctrlKey, shift: event.shiftKey, meta: event.metaKey };
}

export function matchesTalkShortcut(event: KeyboardEvent, shortcut: TalkShortcut) {
  const candidate = shortcutFromEvent(event);
  return Boolean(candidate && sameShortcut(candidate, shortcut));
}

export function sameShortcut(candidate: TalkShortcut, shortcut: TalkShortcut) {
  return candidate.code === shortcut.code && candidate.alt === shortcut.alt && candidate.ctrl === shortcut.ctrl &&
    candidate.shift === shortcut.shift && candidate.meta === shortcut.meta;
}

export function releasesTalkShortcut(event: KeyboardEvent, shortcut: TalkShortcut) {
  return event.code === shortcut.code || (shortcut.alt && event.key === "Alt") ||
    (shortcut.ctrl && event.key === "Control") || (shortcut.shift && event.key === "Shift") ||
    (shortcut.meta && event.key === "Meta");
}

export function talkShortcutLabel(shortcut: TalkShortcut) {
  return [shortcut.ctrl && "Ctrl", shortcut.alt && "Alt", shortcut.shift && "Shift", shortcut.meta && "Super",
    keyLabel(shortcut.code)].filter(Boolean).join(" + ");
}

/** The system-wide accelerator for a shortcut, or null when it would block normal typing. */
export function globalAccelerator(shortcut: TalkShortcut) {
  if (typesText(shortcut)) return null;
  return [shortcut.ctrl && "Control", shortcut.alt && "Alt", shortcut.shift && "Shift", shortcut.meta && "Super",
    shortcut.code].filter(Boolean).join("+");
}

export function isTypingTalkShortcut(event: KeyboardEvent, shortcut: TalkShortcut) {
  return typesText(shortcut) &&
    event.target instanceof Element && Boolean(event.target.closest("input, textarea, select, [contenteditable='true']"));
}
