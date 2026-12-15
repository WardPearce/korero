import {
  bufferFeature, controlsFeature, createPlayer, definePlayerFeature, fullscreenFeature,
  isMediaVolumeCapable, MediaAttachMixin, textCuesFeature, textTrackFeature, volumeFeature,
  type MediaPlaybackRateState, type MediaPlaybackState, type MediaTimeState, type PlayerTarget,
} from "@videojs/html";
import "@videojs/html/video/neutral-skin";
import type { WatchMedia } from "./providers";

interface Commands {
  play(): Promise<void>;
  pause(): void;
  seek(time: number): Promise<number>;
  rate(rate: number): void;
  saveVolume(volume: number, muted: boolean): void;
  fullscreenError(failed: boolean): void;
  fullscreenTarget: HTMLElement;
}

type PartySnapshot = Omit<MediaPlaybackState & MediaTimeState & MediaPlaybackRateState,
  "play" | "pause" | "seek" | "setPlaybackRate" | "autoplay" | "autoplaying" | "loop" | "setLoop">;
type PartyFeature = PartySnapshot & Pick<MediaPlaybackState & MediaTimeState & MediaPlaybackRateState,
  "play" | "pause" | "seek" | "setPlaybackRate" | "autoplay" | "autoplaying" | "loop" | "setLoop"> & {
  updateParty(snapshot: PartySnapshot): void;
};

const commands = new WeakMap<object, Commands>();

// Stock controls use these actions. The synchronizer still writes directly to the underlying media.
const partyFeature = definePlayerFeature<PartyFeature>({
  name: "watchParty",
  state: ({ target, set }) => ({
    paused: true, ended: false, started: false, waiting: false, autoplay: false, autoplaying: false, loop: false,
    currentTime: 0, duration: 0, seeking: false,
    playbackRate: 1, playbackRates: [], playbackRateAvailability: "unavailable",
    updateParty: (snapshot) => set(snapshot),
    async play() { await commands.get(target().media)?.play(); },
    pause() { commands.get(target().media)?.pause(); },
    async seek(time) { return await commands.get(target().media)?.seek(time) ?? 0; },
    setPlaybackRate(rate) { commands.get(target().media)?.rate(rate); },
    // The party follows one shared timeline, so it never loops on its own.
    setLoop() {},
  }),
});

const partyVolume = {
  ...volumeFeature,
  state(context: Parameters<typeof volumeFeature.state>[0]) {
    const volume = volumeFeature.state(context);
    function save() {
      const { media } = context.target();
      if (isMediaVolumeCapable(media)) commands.get(media)?.saveVolume(media.volume, media.muted);
    }
    return {
      ...volume,
      setVolume(value: number) {
        const next = volume.setVolume(value);
        save();
        return next;
      },
      setMuted(value: boolean) {
        const next = volume.setMuted(value);
        save();
        return next;
      },
    };
  },
};

const partyFullscreen = {
  ...fullscreenFeature,
  state(context: Parameters<typeof fullscreenFeature.state>[0]) {
    const fullscreen = fullscreenFeature.state({ ...context, target: () => fullscreenTarget(context.target()) });
    async function change(action: () => Promise<void>) {
      const controls = commands.get(context.target().media);
      controls?.fullscreenError(false);
      try { await action(); }
      catch { controls?.fullscreenError(true); }
    }
    return {
      ...fullscreen,
      requestFullscreen: () => change(fullscreen.requestFullscreen),
      exitFullscreen: () => change(fullscreen.exitFullscreen),
    };
  },
  attach(context: Parameters<NonNullable<typeof fullscreenFeature.attach>>[0]) {
    fullscreenFeature.attach?.({ ...context, target: fullscreenTarget(context.target) });
  },
};

function fullscreenTarget(target: PlayerTarget): PlayerTarget {
  return { ...target, container: commands.get(target.media)?.fullscreenTarget ?? target.container };
}

const fileTextTracks = {
  ...textTrackFeature,
  attach(context: Parameters<NonNullable<typeof textTrackFeature.attach>>[0]) {
    if (context.target.media instanceof HTMLVideoElement) textTrackFeature.attach?.(context);
  },
};

const { PlayerElement } = createPlayer({
  features: [partyFeature, bufferFeature, controlsFeature, partyVolume, partyFullscreen, fileTextTracks, textCuesFeature],
});

class WatchMediaRegistration extends MediaAttachMixin(HTMLElement) {
  media!: WatchMedia;

  getMediaTarget() {
    return this.media;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "watch-party-player": InstanceType<typeof PlayerElement>;
    "watch-party-media-registration": WatchMediaRegistration;
  }
}

if (typeof customElements !== "undefined" && !customElements.get("watch-party-player")) {
  customElements.define("watch-party-player", PlayerElement);
  customElements.define("watch-party-media-registration", WatchMediaRegistration);
}

export function connectPlayerUi(container: HTMLElement, media: WatchMedia, actions: Commands) {
  commands.set(media, actions);
  const registration = document.createElement("watch-party-media-registration");
  registration.media = media;
  container.append(registration);
  return () => {
    registration.remove();
    commands.delete(media);
  };
}

export function updateSkin(skin: HTMLElement, { canPlay, canSeek, keepControlsVisible }: {
  canPlay: boolean; canSeek: boolean; keepControlsVisible: boolean;
}) {
  const root = skin.shadowRoot;
  if (!root) return;
  // Permissions apply to the stock buttons too. Store actions also check permissions for hotkeys and gestures.
  for (const button of root.querySelectorAll<HTMLElement & { disabled: boolean }>("media-play-button, media-playback-rate-radio-group")) {
    button.disabled = !canPlay;
  }
  const slider = root.querySelector<HTMLElement & { disabled: boolean }>("media-time-slider");
  if (slider) slider.disabled = !canSeek;
  const controls = root.querySelector<HTMLElement & { visibility: string }>("media-controls");
  if (controls) controls.visibility = keepControlsVisible ? "always" : "auto";
}

export function prepareSkin(skin: HTMLElement) {
  const root = skin.shadowRoot;
  if (!root) return;
  for (const button of root.querySelectorAll<HTMLElement>("media-cast-button, media-airplay-button, media-pip-button")) {
    button.hidden = true;
  }
  const bar = root.querySelector("media-controls-content");
  const play = bar?.querySelector("media-play-button");
  const fullscreen = bar?.querySelector("media-fullscreen-button");
  function playerSlot(name: string) {
    const slot = document.createElement("slot");
    slot.name = name;
    return slot;
  }
  const previous = playerSlot("previous-video");
  const next = playerSlot("next-video");
  const options = playerSlot("party-options");
  const notice = playerSlot("party-notice");
  play?.before(previous);
  play?.after(next);
  fullscreen?.before(options);
  bar?.before(notice);

  // The stock controls sit in the reserved space below YouTube. Keep the skin's decorative overlays off the embed.
  const style = document.createElement("style");
  style.textContent = `
    :host(.embedded-player) :is(media-controls-backdrop, media-poster, media-buffering-indicator,
      .video-controls-center, .video-status-indicators, media-title) { display: none; }
  `;
  root.append(style);
  return () => {
    for (const slot of [previous, next, options, notice]) slot.remove();
    style.remove();
  };
}
