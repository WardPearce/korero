import { YouTubeAdapter, type YouTubePlayerApi } from "@videojs/youtube-video";
import type { MediaSource } from "korero-chat/source";
import type { PlaybackAdapter } from "./playback";

interface PlayerOptions {
  title: string;
}

type PlayerState = "error" | "blocked" | "ready" | "changed" | "time";
const videoRates = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
export type WatchMedia = HTMLVideoElement | YouTubeAdapter;

interface PlaybackProvider<T extends MediaSource> {
  attach(container: HTMLElement, source: T, options: PlayerOptions, notify: (state: PlayerState) => void): PlaybackAdapter & { media: WatchMedia };
}

const video: PlaybackProvider<Extract<MediaSource, { provider: "video" }>> = {
  attach(container, source, { title }, notify) {
    const element = document.createElement("video");
    element.playsInline = true;
    element.preload = "auto";
    element.setAttribute("aria-label", title);
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    element.addEventListener("loadedmetadata", () => notify("ready"), options);
    element.addEventListener("playing", () => notify("ready"), options);
    element.addEventListener("error", () => notify("error"), options);
    for (const event of ["durationchange", "waiting", "seeked", "ended"]) {
      element.addEventListener(event, () => notify("changed"), options);
    }
    element.addEventListener("timeupdate", () => notify("time"), options);
    element.src = source.url;
    container.append(element);
    let pending = false;
    return {
      media: element,
      smoothRates: true,
      sample: () => element.readyState >= 1 ? { position: element.currentTime, duration: Number.isFinite(element.duration) ? element.duration : 0,
        paused: element.paused, buffering: !element.paused && (element.readyState < 3 || element.seeking),
        ended: element.ended, rate: element.playbackRate, rates: videoRates } : undefined,
      play() {
        if (pending) return;
        pending = true;
        void element.play().catch((error: DOMException) => {
          if (listeners.signal.aborted || error.name === "AbortError") return;
          notify(error.name === "NotAllowedError" ? "blocked" : "error");
        }).finally(() => { pending = false; });
      },
      pause: () => element.pause(),
      seek(position) {
        if (element.seekable.length && position < element.seekable.start(0)) return;
        try { element.currentTime = position; } catch { /* Metadata or a seekable range may still be loading. */ }
      },
      rate(rate) { try { element.playbackRate = rate; } catch { /* The client may restrict this media's rates. */ } },
      volume(volume, muted) { element.volume = volume; element.muted = muted; },
      dispose() {
        listeners.abort();
        element.pause();
        element.removeAttribute("src");
        element.load();
        element.remove();
      },
    };
  },
};

const youtube: PlaybackProvider<Extract<MediaSource, { provider: "youtube" }>> = {
  attach(container, source, { title }, notify) {
    const frame = document.createElement("iframe");
    frame.title = title;
    frame.allow = "autoplay; encrypted-media; fullscreen; picture-in-picture";
    frame.allowFullscreen = true;
    frame.sandbox.add("allow-scripts", "allow-same-origin", "allow-presentation", "allow-popups", "allow-popups-to-escape-sandbox");
    frame.referrerPolicy = "strict-origin-when-cross-origin";
    // Keep the permission boundary on the iframe while Video.js drives its media state.
    const player = new YouTubeAdapter();
    // YouTube's own menu handles quality and captions. Keep it available without reloading the video.
    player.controls = true;
    const origin = location.protocol === "https:" || location.protocol === "http:" ? location.origin : undefined;
    player.source = {
      src: `https://www.youtube-nocookie.com/embed/${encodeURIComponent(source.videoId)}`,
      engine: { youtube: { origin, fs: 0, disablekb: 1 } },
    };
    container.append(frame);
    let visible = false;
    const visibility = new IntersectionObserver(([entry]) => { visible = (entry?.intersectionRatio ?? 0) > 0.5; }, { threshold: [0.5, 0.51] });
    visibility.observe(frame);
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    let buffering = false;
    let volume = 1;
    let muted = false;
    let rates: readonly number[] = [1];

    function availableRates() {
      const engine: (YouTubePlayerApi & { getAvailablePlaybackRates?(): number[] }) | null = player.engine;
      rates = engine?.getAvailablePlaybackRates?.() ?? [1];
    }

    const timeout = setTimeout(() => notify("error"), 20_000);
    player.addEventListener("loadedmetadata", () => {
      clearTimeout(timeout);
      availableRates();
      player.volume = volume;
      player.muted = muted;
      // Video.js does not expose YouTube's blocked-autoplay event as a media event.
      player.engine?.addEventListener("onAutoplayBlocked", () => {
        if (!listeners.signal.aborted) notify("blocked");
      });
      notify("ready");
    }, options);
    player.addEventListener("playing", () => {
      buffering = false;
      availableRates();
      notify("ready");
    }, options);
    player.addEventListener("waiting", () => { buffering = true; notify("changed"); }, options);
    player.addEventListener("pause", () => { buffering = false; }, options);
    player.addEventListener("error", () => { clearTimeout(timeout); notify("error"); }, options);
    for (const event of ["durationchange", "seeked", "ended"]) {
      player.addEventListener(event, () => notify("changed"), options);
    }
    player.addEventListener("timeupdate", () => notify("time"), options);
    player.attach(frame);

    return {
      media: player,
      smoothRates: false,
      sample() {
        if (player.readyState < 1) return undefined;
        return { position: player.currentTime, duration: Number.isFinite(player.duration) ? player.duration : 0,
          rate: player.playbackRate, rates, paused: player.paused, buffering, ended: player.ended };
      },
      play: () => {
        if (!player.readyState || !visible || document.hidden) return;
        void player.play().catch(() => {
          if (!listeners.signal.aborted) notify("blocked");
        });
      },
      pause: () => player.pause(),
      seek: (value) => { player.currentTime = value; },
      rate: (value) => { player.playbackRate = value; },
      volume(value, mute) {
        volume = value;
        muted = mute;
        if (player.readyState) {
          player.volume = value;
          player.muted = mute;
        }
      },
      dispose() {
        listeners.abort();
        visibility.disconnect();
        clearTimeout(timeout);
        player.destroy();
        frame.remove();
      },
    };
  },
};

export function attachPlayback(container: HTMLElement, source: MediaSource, options: PlayerOptions, notify: (state: PlayerState) => void) {
  return source.provider === "youtube" ? youtube.attach(container, source, options, notify) : video.attach(container, source, options, notify);
}
