import { globalShortcut } from "electron";

const modifiers = new Map([["Shift", 1], ["Control", 4], ["Alt", 8], ["Super", 64]]);
const keys = /^(?:Key[A-Z]|Digit[0-9]|F(?:[1-9]|1[0-9]|2[0-4])|Space)$/;

function keysym(code) {
  if (code === "Space") return 32;
  if (code.startsWith("F")) return 0xffbd + Number(code.slice(1));
  return code.at(-1).toLowerCase().charCodeAt(0);
}

function virtualKey(code) {
  if (code === "Space") return 0x20;
  if (code.startsWith("F")) return 0x6f + Number(code.slice(1));
  return code.at(-1).charCodeAt(0);
}

let keyState;

// RegisterHotKey grabs the shortcut but only reports presses, so poll the key until it is released.
async function windowsShortcut(shortcut, parts, key, notify) {
  if (!keyState) {
    const { default: koffi } = await import("koffi");
    keyState = koffi.load("user32.dll").func("short __stdcall GetAsyncKeyState(int vKey)");
  }
  const code = virtualKey(key);
  const down = () => (keyState(code) & 0x8000) !== 0;
  const accelerator = [...parts, key.replace(/^(?:Key|Digit)/, "")].join("+");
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
    const codes = layout.flatMap((symbols, index) => symbols.includes(keysym(key)) ? [first + index] : []);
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
  if (!key || !keys.test(key) || (!parts.length && !key.startsWith("F")) ||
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
