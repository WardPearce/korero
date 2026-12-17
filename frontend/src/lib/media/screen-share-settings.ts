export interface ScreenShareSettings {
  /** Hide your own share's preview while Korero is in the background. The share keeps streaming. */
  hidePreviewInBackground: boolean;
}

export function defaultScreenShareSettings(): ScreenShareSettings {
  return { hidePreviewInBackground: true };
}

const storageKey = "korero:screen-share-settings";

export function readScreenShareSettings(storage: Pick<Storage, "getItem"> = localStorage): ScreenShareSettings {
  const defaults = defaultScreenShareSettings();
  try {
    const saved = JSON.parse(storage.getItem(storageKey) ?? "null") as Record<string, unknown> | null;
    if (!saved || typeof saved !== "object") return defaults;
    return {
      hidePreviewInBackground: saved.hidePreviewInBackground !== false,
    };
  } catch {
    return defaults;
  }
}

export function saveScreenShareSettings(value: ScreenShareSettings, storage: Pick<Storage, "setItem"> = localStorage) {
  try {
    storage.setItem(storageKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}
