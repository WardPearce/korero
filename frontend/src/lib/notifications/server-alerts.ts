import { archivedText } from "#lib/chat/direct-archive";
import type { DirectMessage, Snapshot, VoiceState } from "#lib/connection/client";
import { t } from "#lib/i18n";
import type { NotificationCenter } from "./notifications.svelte";

export function alertMention(notifications: NotificationCenter, origin: string, serverName: string,
  mention: NonNullable<VoiceState["lastMention"]>, snapshot: Snapshot | null | undefined, open: () => void) {
  const channel = snapshot?.channels.find(({ id }) => id === mention.channelId);
  notifications.alert("mentions", {
    sound: "mention",
    title: t("app.mentionedYou", { name: mention.senderName }),
    body: channel ? t("app.mentionLocation", { channel: channel.name, server: serverName }) : serverName,
    preview: mention.text,
    tag: `mention:${origin}/${mention.channelId}`,
    onclick: open,
  });
}

/** Alerts once per sender, so a burst of messages from one person is a single notification. */
export function alertDirectMessages(notifications: NotificationCenter, origin: string, serverName: string, serverId: string | undefined,
  incoming: readonly DirectMessage[], snapshot: Snapshot, open: (accountId: string, displayName: string) => void) {
  const latest = new Map(incoming.map((message) => [message.senderId, message]));
  for (const message of latest.values()) {
    const name = message.senderName ?? snapshot.presence.find(({ accountId }) => accountId === message.senderId)?.displayName ?? t("app.someone");
    notifications.alert("directMessages", {
      sound: "directMessage",
      title: t("app.newDirectMessage", { name }),
      body: serverName,
      // Direct messages are end-to-end encrypted, so the text exists only once this device decrypts it.
      preview: serverId && notifications.preferences.previews
        ? archivedText(serverId, message) : undefined,
      tag: `direct:${origin}/${message.senderId}`,
      onclick: () => open(message.senderId, name),
    });
  }
}
