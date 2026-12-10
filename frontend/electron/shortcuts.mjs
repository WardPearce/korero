/**
 * System-wide shortcuts. They only listen: every key still reaches the focused app, so a shortcut never stops
 * anyone typing. A shortcut is one key, mouse side button or left/right modifier on its own, or up to two of
 * Control, Alt, Shift and Meta (either side) plus one key, written as DOM codes joined by "+", e.g.
 * "Control+Shift+KeyL", "KeyV", "ControlRight" or "Mouse4". Keep in sync with src/lib/media/talk-shortcut.ts.
 */

export const modifierFamilies = new Map([
  ["Control", ["ControlLeft", "ControlRight"]], ["Alt", ["AltLeft", "AltRight"]],
  ["Shift", ["ShiftLeft", "ShiftRight"]], ["Meta", ["MetaLeft", "MetaRight"]],
]);
const familyOf = new Map([...modifierFamilies].flatMap(([family, codes]) => codes.map((code) => [code, family])));

/**
 * DOM code -> [Linux evdev code (X11 keycode - 8) or X11 button, Windows virtual-key code]. A virtual-key code of
 * `scan:N` is resolved from the PS/2 scan code through the current layout, since letters and punctuation move.
 */
const keys = new Map([
  ["Escape", [1, 0x1b]], ["Minus", [12, "scan:0x0c"]], ["Equal", [13, "scan:0x0d"]], ["Backspace", [14, 0x08]],
  ["Tab", [15, 0x09]], ["BracketLeft", [26, "scan:0x1a"]], ["BracketRight", [27, "scan:0x1b"]], ["Enter", [28, 0x0d]],
  ["Semicolon", [39, "scan:0x27"]], ["Quote", [40, "scan:0x28"]], ["Backquote", [41, "scan:0x29"]],
  ["Backslash", [43, "scan:0x2b"]], ["Comma", [51, "scan:0x33"]], ["Period", [52, "scan:0x34"]],
  ["Slash", [53, "scan:0x35"]], ["Space", [57, 0x20]], ["CapsLock", [58, 0x14]], ["NumLock", [69, 0x90]],
  ["ScrollLock", [70, 0x91]], ["IntlBackslash", [86, "scan:0x56"]], ["NumpadMultiply", [55, 0x6a]],
  ["NumpadSubtract", [74, 0x6d]], ["NumpadAdd", [78, 0x6b]], ["NumpadDecimal", [83, 0x6e]],
  ["NumpadEnter", [96, 0x0d]], ["NumpadDivide", [98, 0x6f]], ["PrintScreen", [99, 0x2c]], ["Home", [102, 0x24]],
  ["ArrowUp", [103, 0x26]], ["PageUp", [104, 0x21]], ["ArrowLeft", [105, 0x25]], ["ArrowRight", [106, 0x27]],
  ["End", [107, 0x23]], ["ArrowDown", [108, 0x28]], ["PageDown", [109, 0x22]], ["Insert", [110, 0x2d]],
  ["Delete", [111, 0x2e]], ["Pause", [119, 0x13]], ["ContextMenu", [127, 0x5d]],
  ["ControlLeft", [29, 0xa2]], ["ShiftLeft", [42, 0xa0]], ["ShiftRight", [54, 0xa1]], ["AltLeft", [56, 0xa4]],
  ["ControlRight", [97, 0xa3]], ["AltRight", [100, 0xa5]], ["MetaLeft", [125, 0x5b]], ["MetaRight", [126, 0x5c]],
]);
const letters = "QWERTYUIOP ASDFGHJKL ZXCVBNM".split(" ");
for (const [row, start] of [[0, 16], [1, 30], [2, 44]]) {
  for (const [index, letter] of [...letters[row]].entries()) keys.set(`Key${letter}`, [start + index, `scan:${start + index}`]);
}
for (let digit = 1; digit <= 10; digit++) keys.set(`Digit${digit % 10}`, [digit + 1, `scan:${digit + 1}`]);
for (const [digit, evdev] of [[0, 82], [1, 79], [2, 80], [3, 81], [4, 75], [5, 76], [6, 77], [7, 71], [8, 72], [9, 73]]) {
  keys.set(`Numpad${digit}`, [evdev, 0x60 + digit]);
}
for (let number = 1; number <= 24; number++) {
  const evdev = number <= 10 ? 58 + number : number <= 12 ? 76 + number : 170 + number;
  keys.set(`F${number}`, [evdev, 0x6f + number]);
}
/** Mouse side buttons: X11 button numbers and the XBUTTON virtual keys. */
const buttons = new Map([["Mouse4", [8, 0x05]], ["Mouse5", [9, 0x06]]]);

/** Parses a shortcut into its modifier families and its one key, or throws if it is not allowed. */
export function parse(shortcut) {
  const parts = typeof shortcut === "string" ? shortcut.split("+") : [];
  const key = parts.pop();
  const known = key && (keys.has(key) || buttons.has(key));
  const valid = known && parts.length <= 2 && new Set(parts).size === parts.length &&
    parts.every((part) => modifierFamilies.has(part)) && !(parts.length && familyOf.has(key));
  if (!valid) throw new Error("Invalid system-wide shortcut.");
  return { modifiers: parts, key };
}

/** Whether a shortcut is pressed now: all of its keys are held and no other modifier is. */
function pressed({ modifiers, key }, held) {
  if (!held.has(key)) return false;
  const own = familyOf.get(key);
  for (const [family, codes] of modifierFamilies) {
    const down = own === family ? codes.some((code) => code !== key && held.has(code)) : codes.some((code) => held.has(code));
    if (down !== modifiers.includes(family)) return false;
  }
  return true;
}

/** Whether every key of a pressed shortcut is still held. */
function held({ modifiers, key }, keysHeld) {
  return keysHeld.has(key) && modifiers.every((family) => modifierFamilies.get(family).some((code) => keysHeld.has(code)));
}

/**
 * Turns changes in the set of held keys into presses and releases of shortcuts. Like a key press in the window, a
 * shortcut presses only as its key goes down, not when a modifier lifts while the key is already held.
 */
export class ShortcutTracker {
  #shortcuts = new Map();
  #held = new Set();

  set(shortcuts) {
    const released = [...this.#shortcuts].filter(([shortcut, { active }]) => active && !shortcuts.has(shortcut))
      .map(([shortcut]) => ({ shortcut, pressed: false }));
    this.#shortcuts = new Map([...shortcuts].map(([shortcut, spec]) => [shortcut, this.#shortcuts.get(shortcut) ?? { spec, active: false }]));
    return released;
  }

  update(keysHeld) {
    const changes = [];
    const before = this.#held;
    this.#held = keysHeld;
    for (const [shortcut, state] of this.#shortcuts) {
      if (!state.active && !before.has(state.spec.key) && pressed(state.spec, keysHeld)) {
        state.active = true;
        changes.push({ shortcut, pressed: true });
      } else if (state.active && !held(state.spec, keysHeld)) {
        state.active = false;
        changes.push({ shortcut, pressed: false });
      }
    }
    return changes;
  }

  releaseAll() {
    this.#held = new Set();
    return this.set(new Map());
  }
}

export function globalShortcutsSupported() {
  return process.platform === "win32" || (process.platform === "linux" && Boolean(process.env.DISPLAY));
}

let user32;

/** Polls the keys Windows reports as down, which sees input without taking it from other apps. */
async function windowsListener(onChange) {
  if (!user32) {
    const { default: koffi } = await import("koffi");
    const library = koffi.load("user32.dll");
    user32 = {
      keyState: library.func("short __stdcall GetAsyncKeyState(int vKey)"),
      mapKey: library.func("unsigned int __stdcall MapVirtualKeyW(unsigned int uCode, unsigned int uMapType)"),
    };
  }
  let watched = [];
  const resolve = (code) => {
    const entry = keys.get(code) ?? buttons.get(code);
    const virtual = entry?.[1];
    if (typeof virtual === "number") return virtual;
    return user32.mapKey(Number(virtual.slice(5)), 1); // MAPVK_VSC_TO_VK
  };
  let last = "";
  const poll = setInterval(() => {
    const down = new Set(watched.filter(([, virtual]) => (user32.keyState(virtual) & 0x8000) !== 0).map(([code]) => code));
    const signature = [...down].join();
    if (signature === last) return;
    last = signature;
    onChange(down);
  }, 15);
  return {
    watch(codes) {
      const next = [];
      for (const code of new Set([...codes, ...familyOf.keys()])) {
        const virtual = resolve(code);
        if (!virtual) throw Object.assign(new Error("The shortcut key is unavailable on the current keyboard."), { code });
        next.push([code, virtual]);
      }
      watched = next;
    },
    close: () => clearInterval(poll),
  };
}

/** Listens to raw XInput 2 events on the root window, which X11 sends whichever window has focus. */
async function x11Listener(onChange, lost) {
  const { default: x11 } = await import("x11");
  const display = await new Promise((resolve, reject) => x11.createClient({ disableBigRequests: true },
    (error, connection) => error ? reject(error) : resolve(connection)));
  const client = display.client;
  let closed = false;
  let active = false;
  const close = () => {
    if (closed) return;
    closed = true;
    client.terminate();
  };
  const failed = () => { if (active && !closed) { close(); lost(); } };
  client.on("error", failed);
  client.on("end", failed);
  try {
    const extension = (name) => new Promise((resolve, reject) =>
      client.require(name, (error, value) => error ? reject(error) : resolve(value)));
    await extension("ge");
    const xinput = await extension("xinput");
    if (!xinput.xi2) throw new Error("The X server does not support XInput 2.");
    const byKeycode = new Map([...keys].map(([code, [evdev]]) => [evdev + 8, code]));
    const byButton = new Map([...buttons].map(([code, [button]]) => [button, code]));
    const down = new Set();
    client.on("event", (event) => {
      if (closed) return;
      const code = event.name?.startsWith("XIRawKey") ? byKeycode.get(event.detail)
        : event.name?.startsWith("XIRawButton") ? byButton.get(event.detail) : undefined;
      if (!code) return;
      const press = event.name.endsWith("Press");
      if (press === down.has(code)) return;
      if (press) down.add(code);
      else down.delete(code);
      onChange(new Set(down));
    });
    xinput.XISelectEvents(display.screen[0].root, [{
      deviceId: xinput.AllMasterDevices,
      mask: ["RawKeyPress", "RawKeyRelease", "RawButtonPress", "RawButtonRelease"],
    }]);
    await client.sync();
    active = true;
    return { watch() {}, close };
  } catch (error) {
    close();
    throw error;
  }
}

/** Keeps a set of system-wide shortcuts listened for and reports their presses and releases. */
export class GlobalShortcuts {
  #tracker = new ShortcutTracker();
  #listener;
  #notify = () => {};
  #queue = Promise.resolve();

  configure(shortcuts, notify) {
    const task = this.#queue.then(() => this.#configure(shortcuts, notify));
    this.#queue = task.catch(() => {});
    return task;
  }

  #emit(changes) {
    for (const change of changes) this.#notify(change);
  }

  async #configure(shortcuts, notify) {
    const wanted = new Set(Array.isArray(shortcuts) ? shortcuts.filter((shortcut) => typeof shortcut === "string") : []);
    if (wanted.size > 32) throw new Error("Too many system-wide shortcuts.");
    const supported = globalShortcutsSupported();
    const errors = {};
    const specs = new Map();
    if (supported) {
      for (const shortcut of wanted) {
        try {
          specs.set(shortcut, parse(shortcut));
        } catch (error) {
          errors[shortcut] = error.message;
        }
      }
    }
    if (!specs.size) {
      this.close();
      return { supported, registered: [], errors };
    }
    this.#notify = notify;
    try {
      this.#listener ??= await (process.platform === "win32"
        ? windowsListener((held) => this.#emit(this.#tracker.update(held)))
        : x11Listener((held) => this.#emit(this.#tracker.update(held)), () => {
          this.#listener = undefined;
          this.#emit(this.#tracker.releaseAll());
        }));
    } catch (error) {
      this.close();
      return { supported, registered: [], errors, error: error instanceof Error ? error.message : String(error) };
    }
    // Drop shortcuts whose keys this keyboard cannot report, then watch the rest.
    for (;;) {
      try {
        this.#listener.watch([...specs.values()].flatMap(({ key }) => [key]));
        break;
      } catch (error) {
        const before = specs.size;
        for (const [shortcut, { key }] of specs) {
          if (key === error.code) {
            errors[shortcut] = error.message;
            specs.delete(shortcut);
          }
        }
        if (specs.size === before) throw error;
      }
    }
    this.#emit(this.#tracker.set(specs));
    return { supported, registered: [...specs.keys()], errors };
  }

  close() {
    this.#emit(this.#tracker.releaseAll());
    this.#listener?.close();
    this.#listener = undefined;
  }
}
