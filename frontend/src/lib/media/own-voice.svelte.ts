import type { Member, VoiceState } from "../connection/client";

/** This client's own voice activity in its joined channel, measured from the local microphone. */
let activity = $state.raw<{ connectionId: string; speaking: boolean } | null>(null);

export function reportOwnVoice(next: typeof activity) {
  activity = next;
}

/** Whether to show a member as speaking. This client's own state comes from its microphone, without a server round trip. */
export function memberSpeaking(member: Member, view: Pick<VoiceState, "speaking">) {
  if (member.afk) return false;
  if (activity && member.connectionId === activity.connectionId) return activity.speaking;
  return member.speaking ?? view.speaking.includes(member.connectionId);
}
