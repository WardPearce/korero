import { browserSessions } from "#lib/connection/browser-session";
import { t } from "#lib/i18n";

type Mentions = { accounts?: string[]; roles?: string[] };

/** Runs a desktop session command against the browser session for `origin`. */
export function runBrowserCommand(origin: string, command: string, args?: Record<string, unknown>) {
  if (command === "join_channel") return browserSessions.joinChannel(origin, args?.channelId as string, (args?.password as string | null) ?? undefined);
  const session = browserSessions.session(origin);
  switch (command) {
    case "save_channel": return session.saveChannel(args?.payload as Record<string, unknown>);
    case "delete_channel": return session.deleteChannel(args?.channelId as string);
    case "leave_channel": return session.leaveChannel();
    case "set_presence": return session.setPresence(args);
    case "send_message": return session.channel(args?.channelId as string).send({
      text: args?.text as string, html: args?.html as string | undefined, replyTo: args?.replyTo as string | undefined,
      mentions: args?.mentions as Mentions | undefined, stickerId: args?.stickerId as string | undefined,
    });
    case "edit_message": return session.editMessage(args?.messageId as string, args?.text as string, args?.html as string | undefined,
      args?.mentions as Mentions | undefined);
    case "delete_message": return session.deleteMessage(args?.messageId as string);
    case "rename_emoji": return session.renameCustomEmoji(args?.id as string, args?.name as string);
    case "delete_emoji": return session.deleteCustomEmoji(args?.id as string);
    case "react_message": return session.reactToMessage(args?.channelId as string, args?.messageId as string,
      args?.emoji as string, args?.reacted === true);
    case "pin_message": return session.setMessagePin(args?.channelId as string, args?.messageId as string, args?.pinned === true);
  }
  throw new Error(t("app.voiceDesktopOnly"));
}
