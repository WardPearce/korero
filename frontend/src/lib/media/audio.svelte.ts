import { t } from "#lib/i18n";
import { createContext } from "svelte";
import { messageFrom, desktopApp } from "../connection/client";
import type { DesktopVoice } from "./desktop-voice";
import { defaultAudio, preferences, type AudioPreferences } from "../preferences";
import { isTypingTalkShortcut, matchesTalkShortcut, normalizeShortcut, releasesTalkShortcut, type ShortcutEvent } from "./talk-shortcut";

interface AudioDevice { id: string; label: string }
interface AudioDevices { input: AudioDevice[]; output: AudioDevice[] }

export class AudioSettings {
  readonly available = desktopApp();
  profile = $state.raw<AudioPreferences>(defaultAudio);
  devices = $state.raw<AudioDevices | null>(null);
  error = $state("");
  deviceError = $state("");
  applying = $state(false);
  talking = $state(false);
  /** Set while the talk shortcut is listened for system-wide, so leaving the window must not release it. */
  globalActive = $state(false);
  #loading?: Promise<void>;
  #enumerating?: Promise<void>;
  #talkContext?: { connectionId: string; channelId: string };
  #pressed = false;

  constructor(readonly voice: DesktopVoice) {}

  load() {
    return this.#loading ??= (async () => {
      try {
        const result = await preferences.local.get("audio");
        const saved = { ...defaultAudio, ...(result?.value as Partial<AudioPreferences> | undefined) };
        this.profile = { ...saved, talkShortcut: normalizeShortcut(saved.talkShortcut) ?? defaultAudio.talkShortcut };
        if (this.available) {
          await this.voice.configure(this.profile);
        }
      } catch (error) {
        this.error = messageFrom(error);
      }
    })();
  }

  refreshDevices() {
    if (!this.available) return;
    this.#enumerating ??= navigator.mediaDevices.enumerateDevices()
      .then((devices) => {
        const list = (kind: MediaDeviceKind, label: string) => devices
          .filter(({ kind: type, deviceId }) => type === kind && deviceId && !["default", "communications"].includes(deviceId))
          .map(({ deviceId, label: name }, index) => ({ id: deviceId, label: name || t(label, { number: index + 1 }) }));
        this.devices = { input: list("audioinput", "audio.devices.unnamedMicrophone"), output: list("audiooutput", "audio.devices.unnamedPlayback") };
        this.deviceError = "";
      })
      .catch((error) => { this.deviceError = messageFrom(error); })
      .finally(() => { this.#enumerating = undefined; });
    return this.#enumerating;
  }

  async update<K extends keyof AudioPreferences>(key: K, value: AudioPreferences[K]) {
    if (!this.available || this.applying) return;
    this.applying = true;
    this.error = "";
    try {
      await this.load();
      const profile = { ...this.profile, [key]: value };
      this.resetTalk();
      try {
        await this.voice.configure(profile);
      } catch (error) {
        await this.voice.configure(this.profile).catch(() => {});
        throw error;
      }
      this.profile = profile;
      await preferences.local.put({ key: "audio", value: profile });
    } catch (error) {
      this.error = messageFrom(error);
    } finally {
      this.applying = false;
    }
  }

  setTalkContext(context?: { connectionId: string; channelId: string }) {
    if (!context || context.connectionId !== this.#talkContext?.connectionId || context.channelId !== this.#talkContext?.channelId) {
      this.resetTalk();
    }
    this.#talkContext = context;
  }

  pressTalk() {
    if (this.#pressed || !this.#talkContext || this.applying) return;
    const { transmitMode } = this.profile;
    if (transmitMode !== "pushToTalk" && transmitMode !== "toggleToTalk") return;
    this.#pressed = true;
    if (this.talking && transmitMode === "toggleToTalk") return this.stopTalking();
    this.talking = true;
    this.voice.setTalking(true);
  }

  releaseTalk() {
    this.#pressed = false;
    if (this.profile.transmitMode === "pushToTalk") this.stopTalking();
  }

  talkKeyDown = (event: ShortcutEvent) => {
    const { talkShortcut, transmitMode } = this.profile;
    if (event.defaultPrevented || ("repeat" in event && event.repeat) || !this.#talkContext ||
        (transmitMode !== "pushToTalk" && transmitMode !== "toggleToTalk") ||
        !matchesTalkShortcut(event, talkShortcut) || isTypingTalkShortcut(event, talkShortcut)) return;
    event.preventDefault();
    this.pressTalk();
  };

  talkKeyUp = (event: ShortcutEvent) => {
    if (releasesTalkShortcut(event, this.profile.talkShortcut)) this.releaseTalk();
  };

  talkWindowBlur = () => {
    if (!this.globalActive) this.releaseTalk();
  };

  private stopTalking() {
    if (!this.talking) return;
    this.talking = false;
    this.voice.setTalking(false);
  }

  resetTalk() {
    this.#pressed = false;
    this.stopTalking();
  }

  dispose() {
    this.setTalkContext();
    this.voice.close();
  }
}

export const [getAudioSettings, setAudioSettings] = createContext<AudioSettings>();
