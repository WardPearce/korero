import type { MediaSource } from "korero-chat/source";
import { loadYouTube, type YouTubePlayer } from "./youtube";
import type { PlaybackAdapter } from "./playback";

interface PlayerOptions {
  title: string;
  nativeControls: boolean;
}

type PlayerState = "error" | "blocked" | "ready";
const videoRates = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];

interface PlaybackProvider<T extends MediaSource> {
  attach(container: HTMLElement, source: T, options: PlayerOptions, notify: (state: PlayerState) => void): PlaybackAdapter;
}

const video: PlaybackProvider<Extract<MediaSource, { provider: "video" }>> = {
  attach(container, source, { title }, notify) {
    const element = document.createElement("video");
    element.playsInline = true;
    element.controls = true;
    element.preload = "auto";
    element.setAttribute("aria-label", title);
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    element.addEventListener("loadedmetadata", () => notify("ready"), options);
    element.addEventListener("playing", () => notify("ready"), options);
    element.addEventListener("error", () => notify("error"), options);
    element.src = source.url;
    container.append(element);
    let pending = false;
    return {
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
  attach(container, source, { title, nativeControls }, notify) {
    const frame = document.createElement("iframe");
    frame.title = title;
    frame.allow = "autoplay; encrypted-media; fullscreen; picture-in-picture";
    frame.allowFullscreen = true;
    frame.sandbox.add("allow-scripts", "allow-same-origin", "allow-presentation", "allow-popups", "allow-popups-to-escape-sandbox");
    frame.referrerPolicy = "strict-origin-when-cross-origin";
    const query = new URLSearchParams({
      enablejsapi: "1", playsinline: "1", rel: "0", controls: nativeControls ? "1" : "0",
      fs: nativeControls ? "1" : "0", disablekb: nativeControls ? "0" : "1",
    });
    if (location.protocol === "https:" || location.protocol === "http:") query.set("origin", location.origin);
    frame.src = `https://www.youtube-nocookie.com/embed/${encodeURIComponent(source.videoId)}?${query}`;
    container.append(frame);
    let player: YouTubePlayer | undefined;
    let ready = false;
    let disposed = false;
    let visible = false;
    const visibility = new IntersectionObserver(([entry]) => { visible = (entry?.intersectionRatio ?? 0) > 0.5; }, { threshold: [0.5, 0.51] });
    visibility.observe(frame);
    let volume = 1;
    let muted = false;

    function localAudio() {
      if (!ready || !player) return;
      player.setVolume(volume * 100);
      if (muted) player.mute();
      else player.unMute();
    }

    const timeout = setTimeout(() => { if (!disposed && !ready) notify("error"); }, 20_000);
    void loadYouTube().then((api) => {
      if (disposed) return;
      player = new api.Player(frame, {
        events: {
          onReady: () => {
            ready = true;
            clearTimeout(timeout);
            localAudio();
            notify("ready");
          },
          onStateChange: () => { if (player?.getPlayerState() === 1) notify("ready"); },
          onError: () => { ready = false; clearTimeout(timeout); notify("error"); },
          onAutoplayBlocked: () => notify("blocked"),
        },
      });
    }).catch(() => { if (!disposed) notify("error"); });

    return {
      smoothRates: false,
      sample() {
        if (!ready || !player) return undefined;
        const state = player.getPlayerState();
        return { position: player.getCurrentTime(), duration: player.getDuration(), rate: player.getPlaybackRate(),
          rates: player.getAvailablePlaybackRates() ?? [1], paused: state !== 1 && state !== 3, buffering: state === 3, ended: state === 0 };
      },
      play: () => { if (ready && visible && !document.hidden) player?.playVideo(); },
      pause: () => { if (ready) player?.pauseVideo(); },
      seek: (value) => { if (ready) player?.seekTo(value, true); },
      rate: (value) => { if (ready) player?.setPlaybackRate(value); },
      volume(value, mute) { volume = value; muted = mute; localAudio(); },
      dispose() {
        disposed = true;
        ready = false;
        visibility.disconnect();
        clearTimeout(timeout);
        player?.destroy();
        frame.remove();
      },
    };
  },
};

export function attachPlayback(container: HTMLElement, source: MediaSource, options: PlayerOptions, notify: (state: PlayerState) => void) {
  return source.provider === "youtube" ? youtube.attach(container, source, options, notify) : video.attach(container, source, options, notify);
}
