import { createContext } from "svelte";
import { messageFrom, type Poke, type Snapshot } from "#lib/connection/client";
import { t } from "#lib/i18n";
import { windowActive, type NotificationCenter } from "#lib/notifications/notifications.svelte";
import { speakableText } from "#lib/speech/speech-settings";
import { logPoke } from "./poke-log";

/** One sender's pokes on one server, merged so repeated pokes stack instead of replacing each other. */
export interface IncomingPoke {
  /** `origin/senderId` */
  key: string;
  origin: string;
  serverId: string;
  senderId: string;
  senderName: string;
  /** The newest message any of the merged pokes carried. */
  message?: string;
  count: number;
  receivedAt: number;
  /** Arrived while the window was in the background, so it waits for the user instead of fading. */
  away: boolean;
}

export interface PokeTarget {
  origin: string;
  serverId: string;
  /** The sending account, used to log the poke. */
  ownerId: string;
  /** The connection the request goes through. */
  viewerId: string;
  accountId: string;
  displayName: string;
}

export type PokeStatus = { id: number; kind: "sent" | "error"; text: string };
export type PokeAvailability = "available" | "offline" | "unavailable";

const visibleDuration = 20_000;
/** Time left after the pointer leaves a banner the user paused by hovering. */
const resumeDuration = 6_000;
const statusDuration = 3_000;
const maxIncoming = 4;
/** Servers that predate the retry hint refill one poke every ten seconds. */
const fallbackCooldown = 10_000;

/** Whether the snapshot's server lets the signed-in account poke `accountId` right now. */
export function pokeAvailability(snapshot: Snapshot | null | undefined, accountId: string): PokeAvailability {
  if (!snapshot?.pokeMaxLength || !snapshot.directMessages?.canSend || accountId === snapshot.account.id) return "unavailable";
  return snapshot.presence.some((peer) => peer.accountId === accountId) ? "available" : "offline";
}

export function tooFastMessage(seconds: number) {
  return t("pokes.tooFast", { count: seconds });
}

/** Removes the `CODE: ` prefix some transports put before a server's message. */
function readableError(error: unknown) {
  return messageFrom(error).replace(/^[A-Z_]+: /, "");
}

export class PokeCenter {
  incoming = $state.raw<IncomingPoke[]>([]);
  status = $state.raw<PokeStatus | null>(null);
  /** Per-origin time at which the server accepts pokes again. */
  private cooldowns = $state.raw<ReadonlyMap<string, number>>(new Map());
  private now = $state(Date.now());
  private sending = $state.raw<ReadonlySet<string>>(new Set());
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private statusTimer: ReturnType<typeof setTimeout> | undefined;
  private clock: ReturnType<typeof setInterval> | undefined;
  private statusId = 0;

  constructor(private readonly notifications: NotificationCenter, private readonly hooks: {
    request(viewerId: string, accountId: string, message?: string): Promise<unknown>;
    /** Called when the user clicks a poke's system notification. */
    activate(poke: IncomingPoke): void;
    serverName(origin: string): string;
  }) {}

  receive(origin: string, poke: Poke, serverId: string) {
    if (serverId && this.notifications.isMuted(serverId, poke.senderId)) return;
    if (serverId) {
      void logPoke({ origin, serverId, ownerId: poke.recipientId, peerId: poke.senderId, id: poke.id, direction: "received",
        message: poke.message, createdAt: Date.now() }).catch(() => {});
    }
    // With pokes silenced they still reach direct message history, but nothing interrupts the user.
    if (!this.notifications.allows("pokes")) return;
    const key = `${origin}/${poke.senderId}`;
    const away = !windowActive();
    const known = this.incoming.find((entry) => entry.key === key);
    const entry: IncomingPoke = {
      key, origin, serverId, senderId: poke.senderId, senderName: poke.senderName,
      message: poke.message ?? known?.message, count: (known?.count ?? 0) + 1, receivedAt: Date.now(),
      away: away || Boolean(known?.away),
    };
    this.incoming = [...this.incoming.filter((item) => item.key !== key), entry].slice(-maxIncoming);
    for (const key of this.timers.keys()) if (!this.incoming.some((item) => item.key === key)) this.clearTimer(key);
    if (entry.away) this.clearTimer(key);
    else this.schedule(key, visibleDuration);
    const title = t("pokes.pokedYou", { name: entry.senderName, count: entry.count });
    const spokenMessage = poke.message ? speakableText(poke.message) : "";
    // A poke's message is its whole point, so it shows even with message previews off.
    this.notifications.alert("pokes", {
      sound: "poke", title, body: entry.message ?? this.hooks.serverName(entry.origin), tag: `poke:${key}`,
      speech: spokenMessage
        ? t("speech.pokeWithMessage", { name: entry.senderName, message: spokenMessage })
        : t("speech.poke", { name: entry.senderName }),
      onclick: () => this.hooks.activate(entry),
    });
  }

  dismiss(key: string) {
    this.clearTimer(key);
    this.incoming = this.incoming.filter((entry) => entry.key !== key);
  }

  /** Pauses a banner's countdown while the user hovers or focuses it. */
  hold(key: string, held: boolean) {
    const entry = this.incoming.find((item) => item.key === key);
    if (!entry || entry.away) return;
    if (held) this.clearTimer(key);
    else this.schedule(key, resumeDuration);
  }

  /** Clears every pending poke for a server that disconnected or was removed. */
  forget(origin: string) {
    for (const entry of this.incoming) if (entry.origin === origin) this.clearTimer(entry.key);
    this.incoming = this.incoming.filter((entry) => entry.origin !== origin);
  }

  /** Seconds until `origin` accepts pokes again, or 0. */
  cooldown(origin: string) {
    const until = this.cooldowns.get(origin) ?? 0;
    return Math.max(0, Math.ceil((until - this.now) / 1000));
  }

  isSending(target: Pick<PokeTarget, "origin" | "accountId">) {
    return this.sending.has(`${target.origin}/${target.accountId}`);
  }

  /** Sends a poke. Resolves to an error message, or null once the server accepted it. */
  async send(target: PokeTarget, message?: string): Promise<string | null> {
    const key = `${target.origin}/${target.accountId}`;
    if (this.sending.has(key)) return null;
    const wait = this.cooldown(target.origin);
    if (wait) return tooFastMessage(wait);
    this.sending = new Set([...this.sending, key]);
    const text = message?.trim() || undefined;
    try {
      await this.hooks.request(target.viewerId, target.accountId, text);
      if (target.serverId) {
        void logPoke({ origin: target.origin, serverId: target.serverId, ownerId: target.ownerId, peerId: target.accountId, id: crypto.randomUUID(),
          direction: "sent", message: text, createdAt: Date.now() }).catch(() => {});
      }
      this.show("sent", t("pokes.sent", { name: target.displayName }));
      return null;
    } catch (error) {
      const reason = readableError(error);
      // The server's rate-limit message is English regardless of the client's language.
      const hinted = /try again in (\d+) seconds?/i.exec(reason);
      if (hinted || /too many requests|rate.?limited/i.test(reason)) {
        this.startCooldown(target.origin, hinted ? Number(hinted[1]) * 1000 : fallbackCooldown);
        return tooFastMessage(this.cooldown(target.origin));
      }
      if (/offline/i.test(reason)) return t("pokes.offline", { name: target.displayName });
      return reason;
    } finally {
      const next = new Set(this.sending);
      next.delete(key);
      this.sending = next;
    }
  }

  /** Sends without the message dialog, reporting the outcome in the status toast. */
  async quickSend(target: PokeTarget) {
    const error = await this.send(target);
    if (error) this.show("error", t("pokes.sendFailed", { name: target.displayName, reason: error }));
  }

  /** Re-checks pending pokes after a settings change silences them. */
  applyPreferences() {
    if (!this.notifications.allows("pokes")) for (const entry of this.incoming) this.dismiss(entry.key);
  }

  mute(serverId: string, accountId: string, displayName: string) {
    this.notifications.mute(serverId, accountId, displayName);
    for (const entry of this.incoming) if (entry.serverId === serverId && entry.senderId === accountId) this.dismiss(entry.key);
  }

  unmute(serverId: string, accountId: string) {
    this.notifications.unmute(serverId, accountId);
  }

  isMuted(serverId: string, accountId: string) {
    return this.notifications.isMuted(serverId, accountId);
  }

  dispose() {
    for (const key of [...this.timers.keys()]) this.clearTimer(key);
    clearTimeout(this.statusTimer);
    clearInterval(this.clock);
  }

  private startCooldown(origin: string, duration: number) {
    this.cooldowns = new Map(this.cooldowns).set(origin, Date.now() + duration);
    this.now = Date.now();
    this.clock ??= setInterval(() => {
      this.now = Date.now();
      if ([...this.cooldowns.values()].every((until) => until <= this.now)) {
        clearInterval(this.clock);
        this.clock = undefined;
        this.cooldowns = new Map();
      }
    }, 500);
  }

  private show(kind: PokeStatus["kind"], text: string) {
    clearTimeout(this.statusTimer);
    this.status = { id: ++this.statusId, kind, text };
    this.statusTimer = setTimeout(() => { this.status = null; }, kind === "error" ? statusDuration * 2 : statusDuration);
  }

  private schedule(key: string, duration: number) {
    this.clearTimer(key);
    this.timers.set(key, setTimeout(() => this.dismiss(key), duration));
  }

  private clearTimer(key: string) {
    clearTimeout(this.timers.get(key));
    this.timers.delete(key);
  }
}

export const [getPokes, setPokes] = createContext<PokeCenter>();
