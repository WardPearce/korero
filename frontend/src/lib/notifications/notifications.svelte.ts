import { createContext } from "svelte";
import { windowControl } from "#lib/connection/platform";
import { invokeHost, tauriApp } from "#lib/connection/tauri";
import { speech } from "#lib/speech/speech.svelte";
import { playUiSound, type Sound } from "#lib/ui-sounds";
import {
  isMutedPoker, readNotificationPreferences, saveNotificationPreferences,
  type NotificationKind, type NotificationPreferences,
} from "./notification-preferences";

export interface Alert {
  sound: Sound;
  title: string;
  /** Shown when there is no preview, or previews are off. */
  body?: string;
  /**
   * Message text, shown only when the user allows previews. A promise lets the sound play at
   * once while the text is still being decrypted.
   */
  preview?: string | Promise<string | undefined>;
  /** Read aloud instead of playing `sound` when the user has chosen to hear this kind read out. */
  speech?: string;
  /** Alerts with the same tag replace each other instead of piling up. */
  tag: string;
  /** Runs when the user clicks the system notification, after the window comes forward. */
  onclick?: () => void;
}

/** Whether the user is looking at the window right now. */
export function windowActive() {
  return typeof document !== "undefined" && document.visibilityState === "visible" && document.hasFocus();
}

/** Mobile WebViews have no Notification API. */
export const systemNotificationsSupported = tauriApp() || typeof Notification !== "undefined";

export class NotificationCenter {
  preferences = $state.raw<NotificationPreferences>(readNotificationPreferences());
  /** False when the last change could not be stored. */
  saved = $state(true);
  permission = $state<NotificationPermission>(typeof Notification !== "undefined" ? Notification.permission : "default");

  constructor(private readonly desktop: boolean) {
    if (tauriApp()) void invokeHost<boolean>("notify").then((granted) => {
      this.permission = granted ? "granted" : "default";
    }).catch(() => {});
  }

  /** Whether `kind` may interrupt the user at all. */
  allows(kind: NotificationKind) {
    return this.preferences.enabled && this.preferences[kind].enabled;
  }

  /** Whether system notifications can be shown once the user turns them on. The desktop app needs no prompt. */
  get systemAvailable() {
    return systemNotificationsSupported && (this.desktop || this.permission === "granted");
  }

  update(edit: (preferences: NotificationPreferences) => NotificationPreferences) {
    this.preferences = edit(this.preferences);
    this.saved = saveNotificationPreferences(this.preferences);
  }

  async requestPermission() {
    if (!systemNotificationsSupported) return false;
    if (tauriApp()) {
      const granted = await invokeHost<boolean>("notify", { request: true }).catch(() => false);
      this.permission = granted ? "granted" : "denied";
      return granted;
    }
    try {
      this.permission = await Notification.requestPermission();
    } catch {
      this.permission = Notification.permission;
    }
    return this.permission === "granted";
  }

  /** Plays the kind's sound and, while the window is in the background, raises a system notification. */
  alert(kind: NotificationKind, alert: Alert) {
    if (!this.allows(kind)) return;
    const preferences = this.preferences[kind];
    if (alert.speech && this.readsAloud(kind)) {
      // Spoken pokes replace the cue; if speech can't play, the cue still gets the user's attention.
      void speech.speak(alert.speech).then((spoken) => { if (!spoken && preferences.sound) playUiSound(alert.sound, false); });
    } else if (preferences.sound) playUiSound(alert.sound);
    if (windowActive()) return;
    windowControl("attention");
    if (preferences.system) void this.show(alert);
  }

  /** Only pokes can be read aloud, and only once the user turns that on. */
  private readsAloud(kind: NotificationKind) {
    return kind === "pokes" && speech.settings.enabled && speech.settings.readPokes;
  }

  isMuted(serverId: string, accountId: string) {
    return isMutedPoker(this.preferences, serverId, accountId);
  }

  mute(serverId: string, accountId: string, displayName: string) {
    if (!serverId || this.isMuted(serverId, accountId)) return;
    this.update((value) => ({ ...value, mutedPokers: [...value.mutedPokers, { serverId, accountId, displayName }] }));
  }

  unmute(serverId: string, accountId: string) {
    this.update((value) => ({
      ...value, mutedPokers: value.mutedPokers.filter((entry) => entry.serverId !== serverId || entry.accountId !== accountId),
    }));
  }

  private async show({ title, body, preview, tag, onclick }: Alert) {
    if (!this.systemAvailable) return;
    const text = this.preferences.previews ? await Promise.resolve(preview).catch(() => undefined) : undefined;
    try {
      if (tauriApp()) {
        await invokeHost("notify", { title, body: text || body, tag });
        return;
      }
      // The app already played its own sound for this alert.
      const notification = new Notification(title, { body: text || body, tag, silent: true });
      notification.onclick = () => {
        windowControl("focus");
        window.focus();
        notification.close();
        onclick?.();
      };
    } catch {
      // Some WebViews expose Notification but refuse to construct one.
    }
  }
}

export const [getNotifications, setNotifications] = createContext<NotificationCenter>();
