import { directConversation, type DeviceIdentity } from "korero-chat/source";
import { t } from "#lib/i18n";
import { preferences } from "#lib/preferences";

export function safetyPinKey(serverId: string, ownPublicKey: string, ownId: string, peerId: string): string {
  return `direct-safety-code:${JSON.stringify([serverId, ownPublicKey, ownId, peerId])}`;
}

export async function safetyCodeFor(serverId: string, ownId: string, identity: DeviceIdentity,
  peer: { accountId: string; publicKey: string }): Promise<string> {
  return (await directConversation(serverId, ownId, identity, { ...peer, displayName: "" })).safetyCode;
}

export async function pinSafetyCode(pinKey: string, code: string, isCurrent?: () => boolean): Promise<void> {
  await preferences.transaction("rw", preferences.local, async () => {
    const pinned = await preferences.local.get(pinKey);
    if (isCurrent?.() === false || (pinned && pinned.value !== code)) throw new Error(t("dm.conversation.identityChanged"));
    if (!pinned) await preferences.local.add({ key: pinKey, value: code });
  });
}
