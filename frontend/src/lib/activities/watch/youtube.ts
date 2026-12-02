interface YouTubePlayer {
  getCurrentTime(): number;
  getDuration(): number;
  getPlayerState(): number;
  getPlaybackRate(): number;
  getAvailablePlaybackRates(): number[];
  playVideo(): void;
  pauseVideo(): void;
  seekTo(position: number, allowSeekAhead: boolean): void;
  setPlaybackRate(rate: number): void;
  setVolume(volume: number): void;
  mute(): void;
  unMute(): void;
  destroy(): void;
}

interface YouTubeEvents {
  onReady(): void;
  onStateChange(): void;
  onError(): void;
  onAutoplayBlocked(): void;
}

type YouTubeWindow = Window & {
  YT?: { Player: new (frame: HTMLIFrameElement, options: { events: YouTubeEvents }) => YouTubePlayer };
  onYouTubeIframeAPIReady?: () => void;
};

let loading: Promise<NonNullable<YouTubeWindow["YT"]>> | undefined;

/** Loads the API on the first YouTube source in an open Watch Party. */
export function loadYouTube() {
  const host = window as YouTubeWindow;
  if (host.YT?.Player) return Promise.resolve(host.YT);
  loading ??= new Promise<NonNullable<YouTubeWindow["YT"]>>((resolve, reject) => {
    const previous = host.onYouTubeIframeAPIReady;
    const script = document.createElement("script");
    const finish = () => {
      clearTimeout(timeout);
      host.onYouTubeIframeAPIReady = previous;
      script.remove();
    };
    const fail = () => {
      finish();
      reject(new Error("YouTube IFrame API unavailable"));
    };
    const timeout = setTimeout(fail, 15_000);
    host.onYouTubeIframeAPIReady = () => {
      const api = host.YT;
      if (!api?.Player) { fail(); return; }
      finish();
      resolve(api);
      previous?.();
    };
    script.onerror = fail;
    script.src = "https://www.youtube.com/iframe_api";
    script.referrerPolicy = "strict-origin-when-cross-origin";
    document.head.append(script);
  }).catch((error: unknown) => { loading = undefined; throw error; });
  return loading;
}

export type { YouTubePlayer };
