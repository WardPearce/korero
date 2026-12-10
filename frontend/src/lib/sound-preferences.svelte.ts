import { readCustomSounds, saveCustomSounds, sounds, type Sound } from "./custom-sounds";
import { getSoundFile, removeSoundFile, saveSoundFile } from "./preferences";
import {
  fileLimits, maxSpeechPhraseLength, readSoundSettings, saveSoundSettings, soundStyle, sourceFor, sourcesForStyle,
  type SoundSettings, type SoundSource, type SoundStyle,
} from "./sound-settings";
import { decodeSoundFile, forgetSoundFile, setCustomSounds, setSoundSettings } from "./ui-sounds";

/** `key` names a message at `settings.notifications.soundFile.errors.<key>`. */
export type SoundFileError = "tooLarge" | "tooLong" | "unreadable" | "saveFailed";

/** The settings page's view of every sound: on or off, where it comes from, and the custom cue or file behind it. */
export class SoundPreferences {
  settings = $state.raw<SoundSettings>(readSoundSettings());
  customCues = $state.raw<Partial<Record<Sound, string>>>(readCustomSounds());
  /** Names of the uploaded audio files, loaded from the device database. */
  fileNames = $state.raw<Partial<Record<Sound, string>>>({});
  /** False when the last change to settings or custom cues could not be stored. */
  saved = $state(true);

  constructor() {
    void Promise.all(sounds.map(async (sound) => [sound, (await getSoundFile(sound).catch(() => undefined))?.name] as const))
      .then((entries) => { this.fileNames = Object.fromEntries(entries.filter(([, name]) => name)); });
  }

  source(sound: Sound): SoundSource {
    return sourceFor(this.settings, this.customCues, sound);
  }

  /** Whether this device's sounds are spoken, tones, or a mix of both. */
  get style(): SoundStyle {
    return soundStyle(this.settings, this.customCues);
  }

  /** Switches every sound to spoken lines or tones at once. */
  setStyle(style: Exclude<SoundStyle, "mixed">) {
    this.update({ sources: sourcesForStyle(this.settings, this.customCues, style) });
  }

  enabled(sound: Sound) {
    return !this.settings.disabled.includes(sound);
  }

  private update(changes: Partial<SoundSettings>) {
    this.settings = { ...this.settings, ...changes };
    this.saved = saveSoundSettings(this.settings);
    setSoundSettings(this.settings);
  }

  setVolume(volume: number) {
    this.update({ volume });
  }

  setEnabled(sound: Sound, enabled: boolean) {
    const disabled = this.settings.disabled.filter((entry) => entry !== sound);
    this.update({ disabled: enabled ? disabled : [...disabled, sound] });
  }

  setSource(sound: Sound, source: SoundSource) {
    this.update({ sources: { ...this.settings.sources, [sound]: source } });
  }

  setSpeechPhrase(sound: Sound, phrase: string) {
    this.update({ speechPhrases: { ...this.settings.speechPhrases, [sound]: phrase.slice(0, maxSpeechPhraseLength) } });
  }

  resetSpeechPhrase(sound: Sound) {
    const { [sound]: _removed, ...speechPhrases } = this.settings.speechPhrases;
    this.update({ speechPhrases });
  }

  private storeCues(next: Partial<Record<Sound, string>>) {
    this.saved = saveCustomSounds(next);
    this.customCues = next;
    setCustomSounds(next);
  }

  saveCue(sound: Sound, source: string) {
    this.storeCues({ ...this.customCues, [sound]: source });
  }

  removeCue(sound: Sound) {
    const { [sound]: _removed, ...rest } = this.customCues;
    this.storeCues(rest);
  }

  /** Checks, stores and switches `sound` to the file. Resolves to an error key, or undefined once it is saved. */
  async saveFile(sound: Sound, file: File): Promise<SoundFileError | undefined> {
    if (file.size > fileLimits.bytes) return "tooLarge";
    let data: ArrayBuffer;
    try {
      data = await file.arrayBuffer();
      if ((await decodeSoundFile(data)).duration > fileLimits.seconds) return "tooLong";
    } catch {
      return "unreadable";
    }
    try {
      await saveSoundFile(sound, { name: file.name, data });
    } catch {
      return "saveFailed";
    }
    forgetSoundFile(sound);
    this.fileNames = { ...this.fileNames, [sound]: file.name };
    this.setSource(sound, "file");
    return undefined;
  }

  async removeFile(sound: Sound) {
    await removeSoundFile(sound).catch(() => {});
    forgetSoundFile(sound);
    const { [sound]: _removed, ...rest } = this.fileNames;
    this.fileNames = rest;
  }
}
