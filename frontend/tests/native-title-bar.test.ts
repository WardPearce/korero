import { expect, test } from "bun:test";
import { setNativeTitleBar } from "../src/lib/connection/platform";

test("native title bar synchronization waits for restored account preferences", async () => {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  let nativeTitleBar = false;
  let windowsCreated = 0;
  let currentRenderer = { destroyed: false };

  async function loadRenderer(): Promise<void> {
    if (windowsCreated >= 9) return;
    windowsCreated++;
    const renderer = { destroyed: false };
    currentRenderer = renderer;

    // The layout initially reads device preferences, then restores hosted-account preferences.
    await setNativeTitleBar(false, false);
    if (!renderer.destroyed) await setNativeTitleBar(true, true);
  }

  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      koreroDesktop: {
        async setNativeTitleBar(enabled: boolean) {
          if (nativeTitleBar === enabled) return;
          nativeTitleBar = enabled;
          // Electron recreates the window to change its frame, cancelling this renderer.
          currentRenderer.destroyed = true;
          queueMicrotask(loadRenderer);
        },
      },
    },
  });

  try {
    await loadRenderer();
    for (let turn = 0; turn < 20; turn++) await new Promise((resolve) => setImmediate(resolve));

    // One recreation applies the account preference; the next window must remain stable.
    expect(windowsCreated).toBe(2);
    expect(nativeTitleBar).toBe(true);
  } finally {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
  }
});
