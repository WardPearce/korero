import { globalShortcut } from "electron";

const modifiers = new Map([["Shift", 1], ["Control", 4], ["Alt", 8], ["Super", 64]]);
/**
 * DOM key codes the settings page can record, mapped to the Electron accelerator key, the Windows virtual-key code
 * and the X11 keysym. Keep in sync with supportedCode in src/lib/media/talk-shortcut.ts.
 */
const keys = new Map([
  ["Space", ["Space", 0x20, 0x20]],
  ["Minus", ["-", 0xbd, 0x2d]], ["Equal", ["=", 0xbb, 0x3d]], ["BracketLeft", ["[", 0xdb, 0x5b]],
  ["BracketRight", ["]", 0xdd, 0x5d]], ["Backslash", ["\\", 0xdc, 0x5c]], ["Semicolon", [";", 0xba, 0x3b]],
  ["Quote", ["'", 0xde, 0x27]], ["Backquote", ["`", 0xc0, 0x60]], ["Comma", [",", 0xbc, 0x2c]],
  ["Period", [".", 0xbe, 0x2e]], ["Slash", ["/", 0xbf, 0x2f]],
  ["NumpadDecimal", ["numdec", 0x6e, 0xffae]], ["NumpadAdd", ["numadd", 0x6b, 0xffab]],
  ["NumpadSubtract", ["numsub", 0x6d, 0xffad]], ["NumpadMultiply", ["nummult", 0x6a, 0xffaa]],
  ["NumpadDivide", ["numdiv", 0x6f, 0xffaf]],
  ["Insert", ["Insert", 0x2d, 0xff63]], ["Delete", ["Delete", 0x2e, 0xffff]], ["Home", ["Home", 0x24, 0xff50]],
  ["End", ["End", 0x23, 0xff57]], ["PageUp", ["PageUp", 0x21, 0xff55]], ["PageDown", ["PageDown", 0x22, 0xff56]],
  ["ArrowUp", ["Up", 0x26, 0xff52]], ["ArrowDown", ["Down", 0x28, 0xff54]], ["ArrowLeft", ["Left", 0x25, 0xff51]],
  ["ArrowRight", ["Right", 0x27, 0xff53]],
  ["CapsLock", ["Capslock", 0x14, 0xffe5]], ["ScrollLock", ["Scrolllock", 0x91, 0xff14]],
]);
for (let index = 0; index < 26; index++) {
  const letter = String.fromCharCode(0x41 + index);
  keys.set(`Key${letter}`, [letter, 0x41 + index, 0x61 + index]);
}
for (let digit = 0; digit < 10; digit++) {
  keys.set(`Digit${digit}`, [String(digit), 0x30 + digit, 0x30 + digit]);
  keys.set(`Numpad${digit}`, [`num${digit}`, 0x60 + digit, 0xffb0 + digit]);
}
for (let number = 1; number <= 24; number++) keys.set(`F${number}`, [`F${number}`, 0x6f + number, 0xffbd + number]);

/** Keys that neither type text nor move the caret, so grabbing them alone leaves typing intact. */
const standalone = /^(?:F(?:[1-9]|1[0-9]|2[0-4])|Insert|CapsLock|ScrollLock)$/;

let keyState;

// RegisterHotKey grabs the shortcut but only reports presses, so poll the key until it is released.
async function windowsShortcut(shortcut, parts, key, notify) {
  if (!keyState) {
    const { default: koffi } = await import("koffi");
    keyState = koffi.load("user32.dll").func("short __stdcall GetAsyncKeyState(int vKey)");
  }
  const [name, code] = keys.get(key);
  const down = () => (keyState(code) & 0x8000) !== 0;
  const accelerator = [...parts, name].join("+");
  let poll;
  let released = 0;
  const release = () => {
    if (!poll) return;
    clearInterval(poll);
    poll = undefined;
    released = performance.now();
    notify({ shortcut, pressed: false });
  };
  const registered = globalShortcut.register(accelerator, () => {
    if (poll) return;
    if (!down()) {
      // A repeat queued before the release is stale; anything else was a tap released before we saw it.
      if (performance.now() - released < 100) return;
      notify({ shortcut, pressed: true });
      notify({ shortcut, pressed: false });
      return;
    }
    notify({ shortcut, pressed: true });
    poll = setInterval(() => { if (!down()) release(); }, 15);
  });
  if (!registered) throw new Error("Could not register the system-wide shortcut. It may already be in use.");
  return { shortcut, close: () => { globalShortcut.unregister(accelerator); release(); } };
}

export function globalShortcutsSupported() {
  return process.platform === "win32" || (process.platform === "linux" && Boolean(process.env.DISPLAY));
}

async function x11Shortcut(shortcut, parts, key, notify, lost) {
  const { default: x11 } = await import("x11");
  const display = await new Promise((resolve, reject) => x11.createClient({ disableBigRequests: true },
    (error, connection) => error ? reject(error) : resolve(connection)));
  const client = display.client;
  const root = display.screen[0].root;
  const query = (name, ...args) => new Promise((resolve, reject) =>
    client[name](...args, (error, result) => error ? reject(error) : resolve(result)));
  let held;
  let release;
  let grabError;
  let active = false;
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    clearTimeout(release);
    if (held !== undefined) notify({ shortcut, pressed: false });
    held = undefined;
    client.terminate();
  };
  const failed = (error) => {
    grabError ??= error;
    if (active) lost();
  };
  client.on("error", failed);
  client.on("end", () => failed(new Error("The X11 connection closed.")));
  try {
    const first = display.min_keycode;
    const [layout, mapping] = await Promise.all([
      query("GetKeyboardMapping", first, display.max_keycode - first + 1), query("GetModifierMapping"),
    ]);
    const keysym = keys.get(key)[2];
    const codes = layout.flatMap((symbols, index) => symbols.includes(keysym) ? [first + index] : []);
    if (!codes.length) throw new Error("The shortcut key is unavailable on the current keyboard.");
    const mask = parts.reduce((value, name) => value | modifiers.get(name), 0);
    const locks = [0xffe5, 0xff7f, 0xff14]; // Caps Lock, Num Lock and Scroll Lock.
    const masks = new Set([mask]);
    for (const [index, group] of mapping.entries()) {
      if (group.some((code) => layout[code - first]?.some((symbol) => locks.includes(symbol)))) {
        for (const value of [...masks]) masks.add(value | (1 << index));
      }
    }
    for (const code of codes) for (const value of masks) client.GrabKey(root, false, value, code, 1, 1);
    await client.sync();
    if (grabError) throw new Error("Could not register the system-wide shortcut. It may already be in use.");
    client.on("event", ({ name, keycode }) => {
      if (closed || !codes.includes(keycode)) return;
      if (name === "KeyPress") {
        clearTimeout(release);
        if (held === undefined) notify({ shortcut, pressed: true });
        held = keycode;
      } else if (name === "KeyRelease" && keycode === held) {
        // An X11 repeat is a release followed immediately by another press.
        clearTimeout(release);
        release = setTimeout(() => { held = undefined; notify({ shortcut, pressed: false }); }, 25);
      }
    });
    active = true;
    return { shortcut, close };
  } catch (error) {
    close();
    throw error;
  }
}

function parse(shortcut) {
  const parts = typeof shortcut === "string" ? shortcut.split("+") : [];
  const key = parts.pop();
  if (!key || !keys.has(key) || (!parts.length && !standalone.test(key)) ||
      new Set(parts).size !== parts.length || parts.some((name) => !modifiers.has(name))) {
    throw new Error("Invalid system-wide shortcut.");
  }
  return { parts, key };
}

/** Keeps a set of system-wide shortcuts grabbed and reports their presses and releases. */
export class GlobalShortcuts {
  #current = new Map();
  #queue = Promise.resolve();

  configure(shortcuts, notify) {
    const task = this.#queue.then(() => this.#configure(shortcuts, notify));
    this.#queue = task.catch(() => {});
    return task;
  }

  async #configure(shortcuts, notify) {
    const wanted = new Set(Array.isArray(shortcuts) ? shortcuts.filter((shortcut) => typeof shortcut === "string") : []);
    if (wanted.size > 32) throw new Error("Too many system-wide shortcuts.");
    for (const [shortcut, registration] of this.#current) {
      if (!wanted.has(shortcut)) {
        this.#current.delete(shortcut);
        registration.close();
      }
    }
    if (!wanted.size) return { supported: globalShortcutsSupported(), registered: [], errors: {} };
    if (!globalShortcutsSupported()) return { supported: false, registered: [], errors: {} };
    const errors = {};
    for (const shortcut of wanted) {
      if (this.#current.has(shortcut)) continue;
      try {
        const { parts, key } = parse(shortcut);
        const lost = () => {
          const registration = this.#current.get(shortcut);
          this.#current.delete(shortcut);
          registration?.close();
        };
        this.#current.set(shortcut, process.platform === "win32"
          ? await windowsShortcut(shortcut, parts, key, notify)
          : await x11Shortcut(shortcut, parts, key, notify, lost));
      } catch (error) {
        errors[shortcut] = error instanceof Error ? error.message : String(error);
      }
    }
    return { supported: true, registered: [...this.#current.keys()], errors };
  }

  close() {
    const current = [...this.#current.values()];
    this.#current.clear();
    for (const registration of current) registration.close();
  }
}
