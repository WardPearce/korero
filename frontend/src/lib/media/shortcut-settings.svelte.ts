import { t } from "#lib/i18n";
import { createContext } from "svelte";
import { call, messageFrom } from "../connection/client";
import { watchDesktop } from "../connection/platform";
import { preferences } from "../preferences";
import type { AudioSettings } from "./audio.svelte";
import { globalAccelerator, matchesTalkShortcut, sameShortcut, type TalkShortcut } from "./talk-shortcut";
import { voiceShortcutActions, type VoiceShortcutId } from "./voice-shortcuts";

type VoiceBindings = Partial<Record<VoiceShortcutId, TalkShortcut>>;
export type ShortcutId = VoiceShortcutId | "talk" | "whisper";
type GlobalHandler = (id: ShortcutId, pressed: boolean) => void;
interface GlobalResult { supported: boolean; registered: string[]; errors: Record<string, string> }
type WhisperSettings = { mode: "hold" | "toggle"; shortcut: TalkShortcut };
const defaultWhisper: WhisperSettings = {
  mode: "hold",
  shortcut: { code: "KeyB", alt: true, shift: false, ctrl: false, meta: false },
};

export class ShortcutSettings {
  voice = $state.raw<VoiceBindings>({});
  whisper = $state.raw(defaultWhisper);
  ready = $state(false);
  saving = $state(false);
  error = $state("");
  /** False when this platform cannot grab shortcuts system-wide; unknown until the desktop app answers. */
  globalSupported = $state<boolean>();
  /**
   * Shortcuts currently grabbed system-wide. The OS grab keeps real key events from reaching the window, so the
   * window handlers stay active as a fallback (synthetic input, keys a grab missed) and each action is idempotent.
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
   * Grabs every configured shortcut system-wide while `active` (in a voice channel) on desktop platforms that
   * support it. Shortcuts that cannot be grabbed keep working while the window is focused.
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
          if (!id || (pressed && document.activeElement?.hasAttribute("data-recording-shortcut"))) return;
          for (const handler of this.#handlers) handler(id, pressed);
        });
        const result = await call<GlobalResult>("configure_shortcuts", { shortcuts: [...wanted.keys()] });
        this.#accelerators = new Map([...wanted].filter(([accelerator]) => result.registered.includes(accelerator)));
        this.globalErrors = Object.fromEntries(Object.entries(result.errors).flatMap(([accelerator, message]) => {
          const id = wanted.get(accelerator);
          return id ? [[id, message]] : [];
        }));
        this.globalSupported = result.supported;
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
      this.voice = (voice?.value as VoiceBindings | undefined) ?? {};
      this.whisper = { ...defaultWhisper, ...(whisper?.value as Partial<WhisperSettings> | undefined) };
      await this.audio.load();
      this.ready = true;
    } catch (error) {
      this.error = messageFrom(error);
    }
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

  matchVoiceAction(event: KeyboardEvent) {
    if (!this.ready || event.defaultPrevented || event.repeat) return;
    if (event.target instanceof HTMLElement && (
      event.target.isContentEditable || event.target.closest("input, textarea, select, [role='textbox']") ||
      (event.code === "Space" && event.target.closest("button, a[href], [role='button'], [role='menuitem']"))
    )) return;
    return voiceShortcutActions.find(({ id }) => {
      const binding = this.voice[id];
      return binding && matchesTalkShortcut(event, binding);
    });
  }
}

export const [getShortcutSettings, setShortcutSettings] = createContext<ShortcutSettings>();
