import { t } from "#lib/i18n";
import { createApi, type DirectOperation, type Message, type MessageSearchPage, type PinCursor, type PinnedMessagePage, type RelayResponse, type SearchCursor, type VoiceState } from "korero-chat/source";
import { browserSessions } from "./browser-session";
import { call, desktopApp, watchDesktop } from "./platform";

export {
  isSameDirectMessage, maxAttachmentsPerMessage, messageFrom, offline, requestError,
  type Account, type ChannelData as Channel, type DirectMessage, type DirectMessageChange,
  type DirectMessageReference, type Member, type MemberRequest, type Message, type MessageReaction, type MessageSearchPage, type PinCursor, type PinnedMessagePage, type Poke,
  type ReplyPreview, type SearchCursor, type TypingEntry, typingExpiryMs,
  type RelayResponse, type ScreenShare, type ServerInfo, type Snapshot, type VoiceState,
} from "korero-chat/source";
export { call, desktopApp } from "./platform";

export function directRequest<T>(connectionId: string, kind: DirectOperation, payload: unknown = {}) {
  return desktopApp()
    ? call<T>("direct_request", { connectionId, kind, payload })
    : browserSessions.directRequest<T>(connectionId, kind, payload);
}

export async function channelPins(origin: string, connectionId: string, channelId: string, before?: PinCursor) {
  if (desktopApp()) return call<PinnedMessagePage>("message_pins", { origin, connectionId, channelId, before });
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.pinnedMessages(channelId, before);
}

export async function loadOlderChannelMessages(origin: string, connectionId: string, channelId: string) {
  return desktopApp() ? call<boolean>("load_older_messages", { origin, connectionId, channelId })
    : browserSessions.session(origin).loadOlderMessages(connectionId, channelId);
}

export async function channelSearch(origin: string, connectionId: string, channelId: string, query: string, before?: SearchCursor) {
  if (desktopApp()) return call<MessageSearchPage>("message_search", { origin, connectionId, channelId, query, before });
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.searchMessages(channelId, query, before);
}

export async function channelMessageContext(origin: string, connectionId: string, channelId: string, messageId: string) {
  if (desktopApp()) return call<Message[]>("message_context", { origin, connectionId, channelId, messageId });
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.messageContext(channelId, messageId);
}

/** Sends a typing ping to a channel's readers or a direct conversation partner. */
export async function sendTyping(origin: string, connectionId: string, target: { channelId: string } | { accountId: string }) {
  if (desktopApp()) return call("send_typing", { origin, connectionId, ...target });
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.typing(target);
}

/** Starts the signed-in session for a server prepared with `browserSessions.select` or `prepare_server`. */
export function startSession(origin: string, memberVolumes: Record<string, number>) {
  return desktopApp() ? call("start_session", { origin }) : browserSessions.session(origin).start(memberVolumes);
}

export type DesktopSessionState = Omit<VoiceState, "voice" | "voiceError" | "whisperChannelId">;

export function watchDesktopSession(onState: (state: DesktopSessionState) => void) {
  return watchDesktop<DesktopSessionState>("korero:state", onState);
}

export function apiFor(origin: string) {
  const fetcher = async (input: RequestInfo | URL, init?: RequestInit) => {
    const request = new Request(input, init);
    if (!desktopApp()) return browserSessions.fetch(request);
    const url = new URL(request.url);
    const body = request.body ? (await request.json() as unknown) : null;
    const result = await call<RelayResponse>("api_fetch", {
      origin: url.origin,
      method: request.method,
      path: url.pathname + url.search,
      body,
    });
    if ([204, 205, 304].includes(result.status)) {
      return new Response(null, { status: result.status });
    }
    return Response.json(result.body, { status: result.status });
  };
  return createApi(origin, fetcher);
}

export function initials(name: string) {
  return name.trim().split(/\s+/).slice(0, 2).map((word) => Array.from(word)[0]).join("").toUpperCase();
}

export function shortHost(origin: string) {
  return origin.replace(/^https?:\/\//, "").replace(/\/$/, "");
}

export const messageTime = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});
