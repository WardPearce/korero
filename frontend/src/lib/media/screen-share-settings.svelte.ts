import { readScreenShareSettings, saveScreenShareSettings, type ScreenShareSettings } from "./screen-share-settings";

class ScreenShareSettingsStore {
  value = $state.raw<ScreenShareSettings>(readScreenShareSettings());
  /** False when the last change could not be stored. */
  saved = $state(true);

  update(changes: Partial<ScreenShareSettings>) {
    this.value = { ...this.value, ...changes };
    this.saved = saveScreenShareSettings(this.value);
  }
}

export const screenShareSettings = new ScreenShareSettingsStore();
