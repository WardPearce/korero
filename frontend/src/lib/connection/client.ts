import { t } from "#lib/i18n";
import { activityActionId, createApi, type ActivityOperation, type DirectOperation, type PinCursor, type SearchCursor } from "korero-chat/source";
import { browserSessions } from "./browser-session";

export {
  isSameDirectMessage, kickedCloseCode, maxAttachmentsPerMessage, messageFrom, offline, requestError,
  type Account, type ChannelData as Channel, type DirectMessage, type DirectMessageChange,
  type DirectMessageReference, type Member, type MemberRequest, type Message, type MessageReaction, type MessageSearchPage, type PinCursor, type PinnedMessagePage, type Poke,
  type ReplyPreview, type SearchCursor, type TypingEntry, typingExpiryMs,
  type RelayResponse, type ScreenShare, type ServerInfo, type Snapshot, type VoiceState,
  type ActivityDetail, type ActivityGame, type ActivityGameEvent, type ActivityResult, type ActivitySetting, type ActivitySummary,
} from "korero-chat/source";
export { call, desktopApp } from "./platform";

export function directRequest<T>(connectionId: string, kind: DirectOperation, payload: unknown = {}) {
  return browserSessions.directRequest<T>(connectionId, kind, payload);
}

export async function channelPins(origin: string, connectionId: string, channelId: string, before?: PinCursor) {
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.pinnedMessages(channelId, before);
}

export async function loadOlderChannelMessages(origin: string, connectionId: string, channelId: string) {
  return browserSessions.session(origin).loadOlderMessages(connectionId, channelId);
}

export async function channelSearch(origin: string, connectionId: string, channelId: string, query: string, before?: SearchCursor) {
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.searchMessages(channelId, query, before);
}

export async function channelMessageContext(origin: string, connectionId: string, channelId: string, messageId: string) {
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.messageContext(channelId, messageId);
}

/** Sends a typing ping to a channel's readers or a direct conversation partner. */
export async function sendTyping(origin: string, connectionId: string, target: { channelId: string } | { accountId: string }) {
  const session = browserSessions.session(origin);
  if (session.connectionId !== connectionId) throw new Error(t("errors.connectionChanged"));
  return session.typing(target);
}

/**
 * Sends an activity request from one connection. Actions get a fresh ID so a retried request is never applied twice.
 */
export function activityRequest<T>(origin: string, connectionId: string, kind: ActivityOperation, payload: Record<string, unknown> = {}) {
  const body = kind === "activity.action" && !payload.actionId ? { ...payload, actionId: activityActionId() } : payload;
  try {
    return browserSessions.session(origin).activityRequest<T>(connectionId, kind, body);
  } catch (error) {
    return Promise.reject(error);
  }
}

/** Starts the signed-in session for a server prepared with `browserSessions.select`. */
export function startSession(origin: string, memberVolumes: Record<string, number>) {
  return browserSessions.session(origin).start(memberVolumes);
}

export function apiFor(origin: string) {
  return createApi(origin, (input: RequestInfo | URL, init?: RequestInit) => browserSessions.fetch(new Request(input, init)));
}

export function initials(name: string) {
  return name.trim().split(/\s+/).slice(0, 2).map((word) => Array.from(word)[0]).join("").toUpperCase();
}

export function shortHost(origin: string) {
  return origin.replace(/^https?:\/\//, "").replace(/\/$/, "");
}
