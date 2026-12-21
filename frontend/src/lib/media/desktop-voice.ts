import { t } from "#lib/i18n";
import type { SessionMediaAdapter } from "korero-chat/source";
import type { VoiceState } from "../connection/client";
import { defaultAudio, type AudioPreferences } from "../preferences";
import { selectPlaybackDevice } from "./desktop-audio";
import { voiceE2eeSupport } from "./e2ee/support";
import { MobileCallAudio } from "./mobile-call-audio";
import { reportOwnVoice } from "./own-voice.svelte";
import { WebVoice, type VoiceEvent } from "./web-voice";

/**
 * Desktop voice for every server session. One call runs at a time, so a server that opens voice
 * replaces another server's call.
 */
export class DesktopVoice {
  private audio?: AudioContext;
  private callAudio = new MobileCallAudio();
  private profile = defaultAudio;
  private room?: { origin: string; voice: WebVoice };

  constructor(private readonly changed: (origin: string) => void) {}

  /** The SDK media adapter for `origin`'s session, which opens and closes voice as the session joins and leaves channels. */
  adapter(origin: string): SessionMediaAdapter {
    return {
      voiceE2ee: voiceE2eeSupport() !== null,
      resume: () => { void this.audio?.resume().catch(() => {}); },
      open: (channelId, connectionId, request, onChange, volumes, signedIn) => {
        const previous = this.room?.origin;
        this.room?.voice.close();
        // FastEnhancer and Opus use 48 kHz.
        const audio = this.audio ??= new AudioContext({ sampleRate: 48000 });
        void audio.resume().catch(() => {});
        void selectPlaybackDevice(audio, this.profile.output).catch(() => {});
        const voice: WebVoice = new WebVoice(channelId, connectionId, audio, this.callAudio, request, onChange,
          (speaking) => {
            if (this.room?.voice === voice) reportOwnVoice({ connectionId, speaking });
          }, volumes, this.profile, signedIn);
        this.room = { origin, voice };
        reportOwnVoice({ connectionId, speaking: false });
        if (previous && previous !== origin) this.changed(previous);
        return {
          get channelId() { return voice.channelId; },
          get voice() { return voice.voice; },
          get error() { return voice.error; },
          update: (snapshot) => voice.update(snapshot),
          event: (type, payload) => voice.event(type, payload as VoiceEvent),
          setVolume: (accountId, level) => voice.setVolume(accountId, level),
          close: () => {
            if (this.room?.voice === voice) this.leave(origin);
          },
        };
      },
      stop: () => this.leave(origin),
    };
  }

  status(origin: string): Pick<VoiceState, "voice" | "voiceError" | "whisperChannelId"> {
    const voice = this.room?.origin === origin ? this.room.voice : undefined;
    return { voice: voice?.voice ?? "idle", voiceError: voice?.error ?? null, whisperChannelId: voice?.whisperChannelId };
  }

  async configure(profile: AudioPreferences) {
    if (this.audio && this.profile.output !== profile.output) await selectPlaybackDevice(this.audio, profile.output);
    this.profile = profile;
    await this.room?.voice.configure(profile);
  }

  setTalking(pressed: boolean) {
    this.room?.voice.setTalking(pressed);
  }

  setWhisperTalking(pressed: boolean) {
    this.room?.voice.setWhisperTalking(pressed);
  }

  async setWhisper(connectionId: string, channelId: string, targetId?: string, password?: string) {
    const voice = this.room?.voice;
    if (voice?.connectionId !== connectionId || voice.channelId !== channelId) throw new Error(t("errors.channelChanged"));
    await voice.setWhisper(targetId ? { targetId, password } : undefined);
  }

  leave(origin: string) {
    if (this.room?.origin !== origin) return;
    this.room.voice.close();
    this.room = undefined;
    reportOwnVoice(null);
  }

  close() {
    if (this.room) this.leave(this.room.origin);
    void this.audio?.close().catch(() => {});
    this.audio = undefined;
  }
}
