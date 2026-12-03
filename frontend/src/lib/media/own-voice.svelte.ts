import type { Member, VoiceState } from "../connection/client";

/** This client's own voice activity in its joined channel, measured from the local microphone. */
let activity = $state.raw<{ connectionId: string; speaking: boolean } | null>(null);

export function reportOwnVoice(next: typeof activity) {
  activity = next;
}

/** Whether to show a member of a channel as speaking. Only members of the channel this client has joined are shown speaking.
 * This client's own state comes from its microphone, without a server round trip. */
export function memberSpeaking(member: Member, channelId: string, view: Pick<VoiceState, "speaking" | "snapshot">) {
  if (member.afk || channelId !== view.snapshot?.channelId) return false;
  if (activity && member.connectionId === activity.connectionId) return activity.speaking;
  return member.speaking ?? view.speaking.includes(member.connectionId);
}
