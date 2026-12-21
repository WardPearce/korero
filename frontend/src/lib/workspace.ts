import { createContext, type Snippet } from "svelte";
import type { CustomEmoji, CustomEmojiLimits } from "korero-chat/source";
import type { DirectMessageChange, Member, MemberRequest, VoiceState } from "./connection/client";
import type { DeviceLink } from "./identity/device-link";
import type { VoicePresence } from "./media/voice-shortcuts";
import type { Appearance } from "./theme";
import type { ContactRoute, ContactSession, DirectContact } from "./chat/contact-routes";

export type MobilePane = "servers" | "channels" | "room";
/** What fills the channel content pane. `activity` shows the voice channel's game in place of its chat. */
export type RoomView = "chat" | "contact" | "channelSettings" | "serverSettings" | "activity";
export type ChannelPlacement = "before" | "after" | "inside";

interface Workspace {
  readonly identity: { provider?: string; username: string; publicKey: string } | undefined;
  showAccountSetup(): void;
  createDeviceLink(): Promise<DeviceLink>;
  createAccountRecoveryCode(): Promise<string>;
  signOut(): Promise<boolean>;
  /** Deletes the hosted account from its provider and signs out of every server on this device. */
  deleteHostedAccount(): Promise<boolean>;
  /** Deletes this account and everything it sent from the focused server, then removes the server. */
  deleteServerProfile(): Promise<boolean>;
  readonly appearance: Appearance;
  updateAppearance(edit: (appearance: Appearance) => Appearance): Promise<boolean>;
  readonly view: VoiceState;
  /** The joined voice connection, which may belong to a server other than the focused one. */
  readonly activeVoice: { origin: string; view: VoiceState } | undefined;
  readonly serverOrigin: string;
  readonly serverId: string;
  readonly serverTitle: string;
  readonly bannerImageUrl: string | null;
  readonly canAdminister: boolean;
  readonly serverSettings: Snippet | undefined;
  readonly channelBackgrounds: boolean;
  readonly channelIcons: boolean;
  /** The focused server has channel talk power and requests to talk. */
  readonly talkPower: boolean;
  readonly profilePictures: boolean;
  avatarId(accountId: string): string | null | undefined;
  profilePicture(origin: string, accountId: string, avatarId?: string | null): Promise<string | undefined>;
  cacheProfilePicture(origin: string, accountId: string, avatarId: string | null, data: string | null): void;
  /** The focused server's custom emojis and stickers. */
  readonly customEmojis: readonly CustomEmoji[];
  readonly customEmojiLimits: CustomEmojiLimits | undefined;
  /** A data URL for a custom emoji or sticker on the focused server, or undefined when it can't be loaded. */
  customEmojiImage(id: string, origin?: string): Promise<string | undefined>;
  customEmojisFor(origin: string): readonly CustomEmoji[];
  attachmentLimitFor(origin: string): number;
  serverName(origin: string): string;
  readonly maxAttachmentBytes: number;
  readonly richChat: boolean;
  readonly maxWebSocketBytes: number | undefined;
  readonly screenSharing: boolean;
  cameraViewerTarget: HTMLElement | undefined;
  screenShareViewerTarget: HTMLElement | undefined;
  screenShareControlsTarget: HTMLElement | undefined;
  callShareViewerTarget: HTMLDivElement | undefined;
  callMediaControlsTarget: HTMLDivElement | undefined;
  readonly callPopoutOpen: boolean;
  toggleCallPopout(): void;
  /** Above the chat composer; phones dock the voice toolbar here while the chat is open. */
  voiceToolbarTarget: HTMLElement | undefined;
  readonly voiceE2ee: boolean;
  readonly channelAudioQuality: boolean;
  /** The voice toolbar is docked at the bottom of the shell, so panes must not render their own. */
  readonly mobileVoice: boolean;
  readonly channelWidth: number;
  readonly channelMax: number;
  resizeChannel(value: number, commit: boolean): void;
  readonly pending: string;
  actionError: string;
  selectedChannelId: string | null;
  mobilePane: MobilePane;
  roomView: RoomView;
  /** Open contacts. `allContacts` also includes closed ones. */
  readonly contacts: readonly DirectContact[];
  readonly allContacts: readonly DirectContact[];
  readonly contact: DirectContact | undefined;
  readonly contactSessions: readonly ContactSession[];
  readonly contactFocus: { id: string; createdAt: number; origin: string } | null;
  /** Changes when another conversation or message is opened, but not when a proof links the open contact's routes. */
  readonly contactViewKey: string;
  contactProofCurrent(route: ContactRoute, session: ContactSession): boolean;
  showContact(contact: DirectContact, focus?: { id: string; createdAt: number; origin: string }): void;
  /** Opens the conversation with a member of a server, or the focused one, even before any message was exchanged. */
  showDirectMessage(member: Pick<Member, "accountId" | "displayName">, origin?: string): void;
  closeContact(): void;
  hideDirectContact(contact: DirectContact): Promise<void>;
  blockDirectContact(contact: DirectContact, blocked: boolean): Promise<void>;
  watchDirectChanges(origin: string, connectionId: string, listener: (change: DirectMessageChange) => void): () => void;
  /** Opens the poke dialog for writing a message, on the focused server unless another is given. */
  showPoke(member: Pick<Member, "accountId" | "displayName">, origin?: string): void;
  /** Pokes right away without a message. The outcome appears in the poke status toast. */
  poke(member: Pick<Member, "accountId" | "displayName">): void;
  showConnectionInfo(connectionId: string): void;
  showConnect(address?: string): void;
  showServerSettings(): void;
  run(action: string, command: string, args?: Record<string, unknown>): Promise<boolean>;
  /** Follows a channel's live chat on the focused server without joining it. Pass null to stop. */
  viewChannel(connectionId: string, channelId: string | null): void;
  /**
   * Tells a channel's readers or a direct conversation partner on the given server that this device is typing.
   * Does nothing when the server lacks typing indicators or this device has turned sending them off.
   */
  sendTyping(target: { channelId: string } | { accountId: string }, origin?: string): void;
  canSetVoicePresence(field: VoicePresence): boolean;
  setVoicePresence(field: VoicePresence, value?: boolean, afkMessage?: string): Promise<boolean>;
  runAction(action: string, work: () => Promise<unknown>): Promise<boolean>;
  memberAction(request: MemberRequest): Promise<boolean>;
  /** Asks to talk in the voice channel, or withdraws the request with `cancel`. */
  requestTalk(options?: { message?: string; cancel?: boolean }): Promise<boolean>;
  memberVolume(accountId: string): number;
  setMemberVolume(accountId: string, level: number): Promise<boolean>;
  /** Plays a person at the given volume while it is being adjusted, without saving it. */
  previewMemberVolume(accountId: string, level: number): void;
  reorderChannel(channelId: string, targetId: string, placement: ChannelPlacement, parentId?: string | null): Promise<boolean>;
  disconnect(): Promise<boolean>;
}

export const [getWorkspace, setWorkspace] = createContext<Workspace>();
