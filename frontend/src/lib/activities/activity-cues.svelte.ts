import { playUiSound } from "#lib/ui-sounds";
import { gameAudio } from "./audio/unlock";
import type { ActivityController } from "./state.svelte";

/** Plays the sounds for activity turns, lobby joins and leaves, and an activity closing. Call during component setup. */
export function watchActivityCues(activities: ActivityController) {
  // A short chime when the turn comes round while the game is hidden behind chat. It respects the game volume.
  let lastTurn: { id: string; revision: number; mine: boolean } | undefined;
  let lastLobbyPlayers: Set<string> | undefined;
  let lastActivity: { id: string; channelId: string } | null = null;
  $effect(() => {
    const detail = activities.detail;
    const mine = activities.myTurn;
    const previous = lastTurn;
    lastTurn = detail ? { id: detail.id, revision: detail.revision, mine } : undefined;
    if (detail && mine && !activities.visible && previous?.id === detail.id && !previous.mine && detail.revision > previous.revision) {
      gameAudio.notify("turn");
    }
    // Cue when someone joins or leaves the activity lobby you are in.
    if (!detail || detail.phase !== "lobby") {
      lastLobbyPlayers = undefined;
      return;
    }
    const ids = new Set(detail.players.map(({ accountId }) => accountId));
    const previousPlayers = lastLobbyPlayers;
    lastLobbyPlayers = ids;
    if (!previousPlayers) return;
    const selfId = activities.scope?.snapshot.account.id;
    if ([...ids].some((id) => !previousPlayers.has(id) && id !== selfId)) playUiSound("memberJoined");
    if ([...previousPlayers].some((id) => !ids.has(id) && id !== selfId)) playUiSound("memberLeft");
  });

  // Play a sound when an activity in this voice channel closes.
  $effect(() => {
    const detail = activities.detail;
    const summary = activities.channelActivity;
    const current = detail ? { id: detail.id, channelId: detail.channelId }
      : summary ? { id: summary.id, channelId: summary.channelId } : null;
    const previous = lastActivity;
    lastActivity = current;
    if (previous && !current && previous.channelId === (activities.scope?.channel.id ?? previous.channelId)) {
      playUiSound("activityEnd");
    }
  });
}
