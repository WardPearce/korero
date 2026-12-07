import type { VoiceState } from "#lib/connection/client";
import { playUiSound } from "#lib/ui-sounds";

type RoomSnapshot = NonNullable<VoiceState["snapshot"]>;

/** Plays the UI sounds for changes in a server's voice state as its snapshots arrive. */
export class VoiceCues {
  /** The AFK state this device just asked for, so the snapshot that confirms it doesn't cue a second time. */
  requestedAfk: boolean | undefined;

  announce(origin: string, before: VoiceState, after: VoiceState, joining: boolean) {
    announceOwnChanges(before, after, joining);
    this.announceRejoin(origin, before, after);
    this.announceRoomChanges(before.snapshot, after.snapshot);
  }

  /** Servers this app has been online with, so a retry while first connecting never sounds like a rejoin. */
  private readonly connected = new Set<string>();

  /**
   * Connecting to a server is silent; only voice makes a sound. After a drop the desktop app reconnects by itself and
   * puts you back in your channel, and that snapshot arrives whole, so the channel cue can't see the join: cue it here.
   * Opening the app often retries its first connection (the network isn't up yet), and that is not a rejoin.
   */
  private announceRejoin(origin: string, before: VoiceState, after: VoiceState) {
    if (after.phase !== "online") return;
    const rejoined = before.phase === "reconnecting" && this.connected.has(origin) && Boolean(after.snapshot?.channelId);
    this.connected.add(origin);
    if (rejoined) playUiSound("connect");
  }

  /**
   * Cues screen shares, viewers joining your stream, cameras and members joining or leaving.
   * Shares that were already live on joining stay silent, as do changes while switching channels.
   */
  private announceRoomChanges(before: VoiceState["snapshot"], after: VoiceState["snapshot"]) {
    if (!before || !after || before.channelId !== after.channelId || before.connectionId !== after.connectionId) return;
    const producers = (snapshot: RoomSnapshot, source: "screens" | "cameras") =>
      new Set((snapshot[source] ?? []).map(({ producerId }) => producerId));
    const was = { screens: producers(before, "screens"), cameras: producers(before, "cameras") };
    const now = { screens: producers(after, "screens"), cameras: producers(after, "cameras") };
    const appeared = (source: "screens" | "cameras") => [...now[source]].some((id) => !was[source].has(id));
    const disappeared = (source: "screens" | "cameras") => [...was[source]].some((id) => !now[source].has(id));
    if (appeared("screens")) playUiSound("screenShareStart");
    else if (appeared("cameras")) playUiSound("cameraStart");
    if (disappeared("screens")) playUiSound("screenShareStop");
    else if (disappeared("cameras")) playUiSound("cameraStop");
    // Viewer lists exist only on your own shares. A share that just started or stopped counts as neither.
    const hasNew = (list: string[] | undefined, than: string[] | undefined) => !!list && !!than && list.some((id) => !than.includes(id));
    const ownShares = (after.screens ?? []).filter(({ connectionId }) => connectionId === after.connectionId).map(({ producerId, viewerAccountIds }) =>
      ({ now: viewerAccountIds, was: before.screens?.find((share) => share.producerId === producerId)?.viewerAccountIds }));
    if (ownShares.some(({ now, was }) => hasNew(now, was))) playUiSound("screenShareViewerJoined");
    if (ownShares.some(({ now, was }) => hasNew(was, now))) playUiSound("screenShareViewerLeft");
    this.announceModeration(before, after);
    const others = (snapshot: RoomSnapshot) =>
      new Set(snapshot.members.map(({ connectionId }) => connectionId).filter((id) => id !== after.connectionId));
    const stayed = others(before);
    const present = others(after);
    if ([...present].some((id) => !stayed.has(id))) playUiSound("memberJoined");
    if ([...stayed].some((id) => !present.has(id))) playUiSound("memberLeft");
    const canGrantTalkHere = after.channels?.find((channel) => channel.id === after.channelId)?.canGrantTalk === true;
    const newTalkRequests = (after.members ?? []).filter((member) =>
      member.connectionId !== after.connectionId && member.talkRequest &&
      !before.members?.some((previous) => previous.connectionId === member.connectionId &&
        previous.talkRequest?.requestedAt === member.talkRequest?.requestedAt));
    if (canGrantTalkHere && newTalkRequests.length) playUiSound("talkRequest");
    const previousActivities = new Set((before.activities ?? []).map(({ id }) => id));
    if ((after.activities ?? []).some(({ id, channelId }) => !previousActivities.has(id) && channelId === after.channelId)) playUiSound("activityStart");
  }

  /**
   * Cues a moderator muting, deafening or marking you AFK, and lifting a mute or deafen. Your own
   * toggles cue where they are requested; a moderator change that leaves you as you were stays silent.
   */
  private announceModeration(before: RoomSnapshot, after: RoomSnapshot) {
    const self = (snapshot: RoomSnapshot) => snapshot.members.find(({ connectionId }) => connectionId === after.connectionId);
    const was = self(before);
    const now = self(after);
    if (!was || !now) return;
    const deafened = (member: typeof now) => Boolean(member.deafened || member.adminDeafened);
    const muted = (member: typeof now) => Boolean(member.muted || member.adminMuted || deafened(member));
    if (was.adminDeafened !== now.adminDeafened && deafened(was) !== deafened(now)) playUiSound(deafened(now) ? "deafen" : "undeafen");
    else if (was.adminMuted !== now.adminMuted && muted(was) !== muted(now)) playUiSound(muted(now) ? "mute" : "unmute");
    if (Boolean(was.afk) !== Boolean(now.afk)) {
      if (this.requestedAfk === Boolean(now.afk)) this.requestedAfk = undefined;
      else if (now.afk) playUiSound("afk");
    }
  }
}

/**
 * Cues joining, switching and leaving channels and losing the server from the snapshot, so a
 * move, kick or ban by an admin sounds the same as doing it yourself. Leaving another server's
 * channel to join one here (`joining`) stays silent.
 */
function announceOwnChanges(before: VoiceState, after: VoiceState, joining: boolean) {
  if (before.phase === "online" && after.phase !== "online") {
    playUiSound("disconnect");
    return;
  }
  const was = before.snapshot;
  const now = after.snapshot;
  if (!was || !now || was.connectionId !== now.connectionId || was.channelId === now.channelId) return;
  if (now.channelId) playUiSound("channel");
  else if (!joining) playUiSound("disconnect");
}
