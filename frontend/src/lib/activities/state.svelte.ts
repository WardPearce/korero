import { Capacitor } from "@capacitor/core";
import { t } from "#lib/i18n";
import { createContext } from "svelte";
import type { ActivityClosed, ActivityOperation } from "korero-chat/source";
import { activityRequest, messageFrom, type ActivityDetail, type VoiceState } from "#lib/connection/client";
import { activityTurn, gameClient } from "./catalog";

export interface ActivityHost {
  /** The connection in a voice channel, which may belong to a server other than the focused one. */
  voice(): { origin: string; view: VoiceState } | undefined;
  focusedOrigin(): string;
  /** Whether a server advertises activities. */
  supported(origin: string): boolean;
  roomView(): string;
  showActivity(): void;
  showChat(): void;
}

/**
 * The app's view of activities: which one this device takes part in, the requests it can make, and whether the
 * activity or chat fills the channel content pane. Activities belong to the voice channel the user is in, so they
 * follow the voice connection rather than the focused server.
 */
export class ActivityController {
  browserOpen = $state(false);
  /** The leave confirmation, shown when leaving would forfeit a running game. */
  confirmLeave = $state(false);
  error = $state("");
  /** The request in flight, such as `activity.start`, so its button can show progress. */
  busy = $state("");
  /** A channel whose activity opens once this device has joined its voice channel. */
  pendingChannel = $state<string | null>(null);
  private completed = $state.raw<{ origin: string; connectionId: string; detail: ActivityDetail } | null>(null);
  private resultTimer: ReturnType<typeof setTimeout> | undefined;
  /** Serialises every game action from both the board and its accessible controls. */
  private actionQueue: Promise<unknown> = Promise.resolve();

  constructor(private readonly host: ActivityHost) {}

  /** The voice connection, when it is online on a server with activities. */
  get scope() {
    const voice = this.host.voice();
    const snapshot = voice?.view.snapshot;
    if (!voice || voice.view.phase !== "online" || !snapshot?.channelId || !this.host.supported(voice.origin)) return undefined;
    const channel = snapshot.channels.find(({ id }) => id === snapshot.channelId);
    if (!channel) return undefined;
    return { origin: voice.origin, connectionId: snapshot.connectionId, channel, snapshot, view: voice.view };
  }

  /** The activity this device plays in or watches. */
  get detail(): ActivityDetail | null {
    const scope = this.scope;
    const detail = scope?.view.activity;
    return detail && detail.channelId === scope.channel.id ? detail : null;
  }

  get closedResult() {
    const scope = this.scope;
    const completed = this.completed;
    if (!scope || !completed || this.detail || this.host.focusedOrigin() !== completed.origin || scope.origin !== completed.origin ||
        scope.connectionId !== completed.connectionId || scope.channel.id !== completed.detail.channelId) return null;
    return completed.detail;
  }

  showClosedResult(origin: string, connectionId: string, detail: ActivityDetail, closed: ActivityClosed) {
    if (!closed.result || closed.activityId !== detail.id) return;
    clearTimeout(this.resultTimer);
    this.completed = { origin, connectionId, detail: { ...detail, phase: "finished", result: closed.result,
      permissions: { ...detail.permissions, rematch: false } } };
    this.resultTimer = setTimeout(() => { this.completed = null; }, 6000);
  }

  /** The activity running in the voice channel, whether or not this device has joined it. */
  get channelActivity() {
    const scope = this.scope;
    return scope?.snapshot.activities?.find(({ channelId }) => channelId === scope.channel.id) ?? null;
  }

  get games() {
    return (this.scope?.snapshot.activityGames ?? []).filter(({ id }) => this.supportsRenderer(id));
  }

  /**
   * The activity fills the content pane: it is open, the voice server is the one in view, and there is an activity
   * to show, either one this device joined or one in the channel it can join or watch.
   */
  get visible() {
    return this.host.roomView() === "activity" && this.host.focusedOrigin() === this.scope?.origin && Boolean(this.detail ?? this.channelActivity);
  }

  /** It is this viewer's turn in the running game. */
  get myTurn() {
    const detail = this.detail;
    return Boolean(detail && detail.you.seat !== null && detail.you.controlling && activityTurn(detail) === detail.you.seat);
  }

  /** Whether the client can draw this game at the version the server runs. */
  playable(gameId: string, version: number) {
    return this.supportsRenderer(gameId) && gameClient(gameId)?.version === version;
  }

  supportsRenderer(gameId: string) {
    return Capacitor.getPlatform() !== "ios" || gameClient(gameId)?.renderer !== "svelte";
  }

  /** Opens the activity pane, or the browser when nothing is running here yet. */
  openFromToolbar() {
    this.error = "";
    if (this.detail || this.channelActivity) this.host.showActivity();
    else this.browserOpen = true;
  }

  open() { this.host.showActivity(); }
  backToChat() { this.host.showChat(); }

  /** Sends a request from the voice connection, tracking progress and errors for the UI. */
  async run<T = unknown>(kind: ActivityOperation, payload: Record<string, unknown> = {}) {
    const scope = this.scope;
    if (!scope || this.busy) return undefined;
    this.busy = kind;
    this.error = "";
    try {
      return await activityRequest<T>(scope.origin, scope.connectionId, kind, payload);
    } catch (error) {
      this.error = messageFrom(error);
      return undefined;
    } finally {
      this.busy = "";
    }
  }

  async create(gameId: string, settings: Record<string, unknown>) {
    const scope = this.scope;
    if (!scope) return false;
    const created = await this.run("activity.create", { channelId: scope.channel.id, gameId, settings });
    if (!created) return false;
    this.browserOpen = false;
    this.host.showActivity();
    return true;
  }

  async join(activityId: string, as: "player" | "spectator") {
    const joined = await this.run(as === "player" ? "activity.join" : "activity.spectate", { activityId });
    if (joined) this.host.showActivity();
    return Boolean(joined);
  }

  /** Leaves the activity. While a game runs, asks first, because leaving forfeits. */
  async leave(confirmed = false) {
    const detail = this.detail;
    if (!detail) return;
    if (!confirmed && detail.phase === "playing" && detail.you.seat !== null && this.channelActivity?.competitive !== false) {
      this.confirmLeave = true;
      return;
    }
    this.confirmLeave = false;
    this.error = "";
    await this.run("activity.leave", { activityId: detail.id });
    if (!this.error) this.host.showChat();
  }

  async ready(ready: boolean) {
    const result = await this.withActivity("activity.ready", { ready });
    await this.resync().catch(() => {});
    return result;
  }
  async start() {
    const detail = this.detail;
    const scope = this.scope;
    if (!detail || !scope || this.busy) return;
    this.busy = "activity.start";
    this.error = "";
    try {
      await activityRequest(scope.origin, scope.connectionId, "activity.start", { activityId: detail.id });
    } catch (error) {
      const message = messageFrom(error);
      if (!/already started/i.test(message) && !/conflict/i.test(message)) this.error = message;
    } finally {
      this.busy = "";
    }
    await this.resync().catch(() => {});
  }
  configure(settings: Record<string, unknown>) { return this.withActivity("activity.configure", { settings }); }
  rematch() { return this.withActivity("activity.rematch"); }
  end() { return this.withActivity("activity.end"); }

  rendererRequest<T>(activityId: string, kind: ActivityOperation, payload: Record<string, unknown> = {}) {
    const scope = this.scope;
    if (!scope || this.detail?.id !== activityId) return Promise.reject(new Error(t("errors.connectionChanged")));
    return activityRequest<T>(scope.origin, scope.connectionId, kind, { activityId, ...payload });
  }

  async sampleClock(activityId: string) {
    const sent = Date.now();
    const current = await this.rendererRequest<ActivityDetail>(activityId, "activity.state.get");
    return current.serverTime - (sent + Date.now()) / 2;
  }

  /** A game action. Rejections are thrown so the board can restore the authoritative state. */
  act(action: unknown, stateRevision?: number): Promise<number> {
    const target = this.detail?.id;
    const connection = this.scope?.connectionId;
    const run = this.actionQueue.then(async () => {
      const scope = this.scope;
      const detail = this.detail;
      if (!scope || !detail || detail.id !== target || scope.connectionId !== connection) throw new Error(t("errors.connectionChanged"));
      const result = await activityRequest<{ revision: number }>(scope.origin, scope.connectionId, "activity.action",
        { activityId: detail.id, revision: stateRevision ?? detail.stateRevision, action });
      return result.revision;
    });
    this.actionQueue = run.catch(() => {});
    return run;
  }

  /** Fetches the full state, after a rejected action or a missed update. */
  async resync() {
    const scope = this.scope;
    const detail = this.detail;
    if (!scope || !detail) return;
    await activityRequest(scope.origin, scope.connectionId, "activity.state.get", { activityId: detail.id });
  }

  private withActivity(kind: ActivityOperation, payload: Record<string, unknown> = {}) {
    const detail = this.detail;
    return detail ? this.run(kind, { activityId: detail.id, ...payload }) : Promise.resolve(undefined);
  }
}

export const [getActivities, setActivities] = createContext<ActivityController>();
