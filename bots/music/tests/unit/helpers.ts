import { EventEmitter } from "node:events";
import type { PlayerEvents } from "../../src/voice/player.ts";
import type { TrackInfo } from "../../src/youtube/types.ts";
import type { PlayRequest } from "../../src/youtube/input.ts";
import { MusicController, type ControllerOptions } from "../../src/queue/manager.ts";
import { silentLogger } from "../../src/utils/logger.ts";
import { plainText } from "../../src/utils/rich.ts";

export const track = (id: string, durationSeconds: number | null = 180, extra: Partial<TrackInfo> = {}): TrackInfo => {
  const videoId = id.padEnd(11, "x").slice(0, 11);
  return { id: videoId, title: id, artist: null, uploader: "Uploader", durationSeconds, thumbnail: null,
    url: `https://www.youtube.com/watch?v=${videoId}`, isLive: false, ...extra };
};

/** Records what the controller asks of the player and lets tests fire player events. */
export class FakePlayer extends EventEmitter<PlayerEvents> {
  calls: string[] = [];
  playing?: { track: TrackInfo; startMs: number };
  outputEnabled = false;
  volume = 0;
  positionMs = 0;

  play(track: TrackInfo, startMs = 0) { this.calls.push(`play ${track.title} @${startMs}`); this.playing = { track, startMs }; }
  pause() { this.calls.push("pause"); }
  resume() { this.calls.push("resume"); }
  stop() { if (this.playing) this.calls.push("stop"); this.playing = undefined; }
  setVolume(volume: number) { this.volume = volume; }
  setOutputEnabled(enabled: boolean) { this.outputEnabled = enabled; }
}

export class FakeExtractor {
  tracks = new Map<string, TrackInfo>();
  playlistTracks: TrackInfo[] = [];
  playlistTitle: string | null = "Mixtape";
  requests: string[] = [];
  failure?: Error;

  async resolve(request: Extract<PlayRequest, { kind: "video" | "search" }>) {
    this.requests.push(request.kind === "video" ? request.id : request.query);
    if (this.failure) throw this.failure;
    const key = request.kind === "video" ? request.id : request.query;
    const found = this.tracks.get(key);
    if (!found) throw new Error(`no fake track for ${key}`);
    return found;
  }

  async playlist(request: Extract<PlayRequest, { kind: "playlist" }>, limit: number) {
    const start = Math.max(0, this.playlistTracks.findIndex((track) => track.id === request.startId));
    return { title: this.playlistTitle, tracks: this.playlistTracks.slice(start, start + limit) };
  }
}

export function controllerFixture(options: Partial<ControllerOptions> = {}) {
  const player = new FakePlayer();
  const extractor = new FakeExtractor();
  const announcements: string[] = [];
  const voice = { joins: 0, leaves: 0, fail: undefined as Error | undefined,
    async join() { this.joins++; if (this.fail) throw this.fail; }, async leave() { this.leaves++; } };
  const controller = new MusicController({
    player: player as unknown as ControllerOptions["player"], extractor, voice, logger: silentLogger,
    announce: (content) => announcements.push(plainText(content)), maxQueueSize: 5, maxTrackDurationSeconds: 600, maxPlaylistItems: 3, volume: 40,
    ...options,
  });
  return { controller, player, extractor, announcements, voice };
}

export const requester = { accountId: "11111111-1111-4111-8111-111111111111", displayName: "Ana" };
export const searchFor = (query: string): PlayRequest => ({ kind: "search", query, target: `ytsearch1:${query}` });
