import { t } from "#lib/i18n";
import { createContext } from "svelte";
import { call, messageFrom } from "../connection/client";
import { watchDesktop } from "../connection/platform";
import type { AudioSettings } from "./audio.svelte";
import { defaultAudio, preferences } from "../preferences";
import { eventCode, globalAccelerator, matchesTalkShortcut, normalizeShortcut, sameShortcut, type ShortcutEvent, type TalkShortcut } from "./talk-shortcut";
import { voiceShortcutActions, type VoiceShortcutId } from "./voice-shortcuts";

type VoiceBindings = Partial<Record<VoiceShortcutId, TalkShortcut>>;
export type ShortcutId = VoiceShortcutId | "talk" | "whisper";
type GlobalHandler = (id: ShortcutId, pressed: boolean) => void;
/** `errors` are per shortcut; `error` is set when nothing could be listened for at all. */
interface GlobalResult { supported: boolean; registered: string[]; errors: Record<string, string>; error?: string }
type WhisperSettings = { mode: "hold" | "toggle"; shortcut: TalkShortcut };
const defaultWhisper: WhisperSettings = {
  mode: "hold",
  shortcut: { keys: ["Alt", "KeyB"] },
};

function shortcutLabel(id: ShortcutId) {
  if (id === "talk") return "shortcuts.talkShortcut";
  if (id === "whisper") return "shortcuts.whisperShortcut";
  return voiceShortcutActions.find((action) => action.id === id)?.label ?? id;
}

export class ShortcutSettings {
  voice = $state.raw<VoiceBindings>({});
  whisper = $state.raw(defaultWhisper);
  ready = $state(false);
  saving = $state(false);
  error = $state("");
  /** False when this platform cannot grab shortcuts system-wide; unknown until the desktop app answers. */
  globalSupported = $state<boolean>();
  /**
   * Shortcuts currently listened for system-wide. Keys still reach every app, including this window, so presses
   * reported while the window has focus are left to the window handlers, which know when someone is typing.
   */
  globalIds = $state.raw<ReadonlySet<ShortcutId>>(new Set());
  globalErrors = $state.raw<Partial<Record<ShortcutId, string>>>({});
  #handlers = new Set<GlobalHandler>();
  #accelerators = new Map<string, ShortcutId>();
  #unlisten?: () => void;
  #syncing = Promise.resolve();
  #generation = 0;

  constructor(readonly audio: AudioSettings) {}

  /**
   * Listens for every configured shortcut system-wide while `active` (in a voice channel) on desktop platforms that
   * support it. A shortcut the desktop app rejects is cleared, so it isn't left looking bound.
   * Reads its reactive inputs synchronously, so calling it from an effect re-syncs whenever a binding changes.
   */
  syncGlobal(active: boolean) {
    if (!this.audio.available) return;
    const wanted = new Map<string, ShortcutId>();
    const add = (id: ShortcutId, shortcut?: TalkShortcut) => {
      const accelerator = shortcut && globalAccelerator(shortcut);
      if (accelerator && !wanted.has(accelerator)) wanted.set(accelerator, id);
    };
    if (active && this.ready) {
      const { transmitMode, talkShortcut } = this.audio.profile;
      if (transmitMode === "pushToTalk" || transmitMode === "toggleToTalk") add("talk", talkShortcut);
      add("whisper", this.whisper.shortcut);
      for (const { id } of voiceShortcutActions) add(id, this.voice[id]);
    }
    const generation = ++this.#generation;
    this.#syncing = this.#syncing.then(async () => {
      if (generation !== this.#generation) return;
      try {
        if (wanted.size) this.#unlisten ??= await watchDesktop<{ shortcut: string; pressed: boolean }>("korero:shortcut", ({ shortcut, pressed }) => {
          const id = this.#accelerators.get(shortcut);
          if (!id || (pressed && document.hasFocus())) return;
          for (const handler of this.#handlers) handler(id, pressed);
        });
        const result = await call<GlobalResult>("configure_shortcuts", { shortcuts: [...wanted.keys()] });
        this.#accelerators = new Map([...wanted].filter(([accelerator]) => result.registered.includes(accelerator)));
        this.globalErrors = result.error ? Object.fromEntries([...wanted.values()].map((id) => [id, result.error])) : {};
        this.globalSupported = result.supported;
        const failed = Object.entries(result.errors).flatMap(([accelerator, message]) => {
          const id = wanted.get(accelerator);
          return id ? [[id, message] as const] : [];
        });
        if (failed.length && generation === this.#generation) void this.clearFailed(failed);
      } catch (error) {
        this.#accelerators = new Map();
        this.globalErrors = Object.fromEntries([...wanted.values()].map((id) => [id, messageFrom(error)]));
      }
      this.globalIds = new Set(this.#accelerators.values());
      this.audio.globalActive = this.globalIds.has("talk");
    });
  }

  /** Receives presses and releases of shortcuts grabbed system-wide. */
  onGlobal(handler: GlobalHandler) {
    this.#handlers.add(handler);
    return () => { this.#handlers.delete(handler); };
  }

  dispose() {
    if (!this.audio.available) return;
    this.#generation++;
    this.#accelerators = new Map();
    this.globalIds = new Set();
    this.audio.globalActive = false;
    this.#unlisten?.();
    this.#unlisten = undefined;
    void call("configure_shortcuts", { shortcuts: [] }).catch(() => {});
  }

  async load() {
    try {
      const [voice, whisper] = await preferences.local.bulkGet(["voice-shortcuts", "whisper"]);
      this.voice = Object.fromEntries(Object.entries((voice?.value ?? {}) as Record<string, unknown>).flatMap(([id, value]) => {
        const shortcut = normalizeShortcut(value);
        return shortcut && voiceShortcutActions.some((action) => action.id === id) ? [[id, shortcut]] : [];
      }));
      const saved = { ...defaultWhisper, ...(whisper?.value as Partial<WhisperSettings> | undefined) };
      this.whisper = { ...saved, shortcut: normalizeShortcut(saved.shortcut) ?? defaultWhisper.shortcut };
      await this.audio.load();
      this.ready = true;
    } catch (error) {
      this.error = messageFrom(error);
    }
  }

  /** Clears shortcuts the desktop app could not listen for, or puts a required one back to its default. */
  private async clearFailed(failed: readonly (readonly [ShortcutId, string])[]) {
    const messages: string[] = [];
    try {
      const voice = { ...this.voice };
      for (const [id, message] of failed) {
        messages.push(t("settings.shortcuts.cleared", { name: t(shortcutLabel(id)), message }));
        if (id === "talk") {
          if (this.audio.available && !sameShortcut(this.audio.profile.talkShortcut, defaultAudio.talkShortcut)) {
            await this.audio.update("talkShortcut", defaultAudio.talkShortcut);
          }
        } else if (id === "whisper") {
          if (!sameShortcut(this.whisper.shortcut, defaultWhisper.shortcut)) {
            this.whisper = { ...this.whisper, shortcut: defaultWhisper.shortcut };
            await preferences.local.put({ key: "whisper", value: this.whisper });
          }
        } else delete voice[id];
      }
      if (Object.keys(voice).length !== Object.keys(this.voice).length) {
        await preferences.local.put({ key: "voice-shortcuts", value: voice });
        this.voice = voice;
      }
    } catch (error) {
      messages.push(messageFrom(error));
    }
    this.error = messages.join(" ");
  }

  /** Whether any shortcut uses a key or mouse button, so its default action can be held back. */
  binds(event: ShortcutEvent) {
    const code = eventCode(event);
    const bindings = [this.whisper.shortcut, ...Object.values(this.voice)];
    if (this.audio.available) bindings.push(this.audio.profile.talkShortcut);
    return Boolean(code) && bindings.some((binding) => binding?.keys.at(-1) === code);
  }

  private conflict(id: VoiceShortcutId | "talk" | "whisper", shortcut: TalkShortcut) {
    if (this.audio.available) {
      if (id !== "talk" && sameShortcut(shortcut, this.audio.profile.talkShortcut)) return "shortcuts.talkShortcut";
      if (id !== "whisper" && sameShortcut(shortcut, this.whisper.shortcut)) return "shortcuts.whisperShortcut";
    }
    return voiceShortcutActions.find((action) => {
      const binding = this.voice[action.id];
      return action.id !== id && binding && sameShortcut(shortcut, binding);
    })?.label;
  }

  private async save(work: () => Promise<void>, id?: VoiceShortcutId | "talk" | "whisper", shortcut?: TalkShortcut) {
    if (!this.ready || this.saving) return;
    this.error = "";
    const conflict = id && shortcut && this.conflict(id, shortcut);
    if (conflict) {
      this.error = t("shortcuts.conflict", { name: t(conflict) });
      return;
    }
    this.saving = true;
    try {
      await work();
    } catch (error) {
      this.error = messageFrom(error);
    } finally {
      this.saving = false;
    }
  }

  setVoice(id: VoiceShortcutId, shortcut?: TalkShortcut) {
    return this.save(async () => {
      const next = { ...this.voice };
      if (shortcut) next[id] = shortcut;
      else delete next[id];
      await preferences.local.put({ key: "voice-shortcuts", value: next });
      this.voice = next;
    }, id, shortcut);
  }

  setTalk(shortcut: TalkShortcut) {
    if (!this.audio.available || this.audio.applying) return;
    return this.save(async () => {
      await this.audio.update("talkShortcut", shortcut);
      this.error = this.audio.error;
    }, "talk", shortcut);
  }

  setWhisper(update: Partial<WhisperSettings>) {
    return this.save(async () => {
      const next = { ...this.whisper, ...update };
      await preferences.local.put({ key: "whisper", value: next });
      this.whisper = next;
    }, "whisper", update.shortcut);
  }

  matchVoiceAction(event: ShortcutEvent) {
    if (!this.ready || event.defaultPrevented || ("repeat" in event && event.repeat)) return;
    if (event.target instanceof HTMLElement && (
      event.target.isContentEditable || event.target.closest("input, textarea, select, [role='textbox']") ||
      (eventCode(event) === "Space" && event.target.closest("button, a[href], [role='button'], [role='menuitem']"))
    )) return;
    return voiceShortcutActions.find(({ id }) => {
      const binding = this.voice[id];
      return binding && matchesTalkShortcut(event, binding);
    });
  }
}

export const [getShortcutSettings, setShortcutSettings] = createContext<ShortcutSettings>();
