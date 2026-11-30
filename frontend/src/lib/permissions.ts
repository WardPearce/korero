/** Labels for server and channel permissions, shared by the role editor and channel settings. */
export const permissionLabels = {
  join: "permissions.join", speak: "permissions.speak", text: "permissions.text", createChannels: "permissions.createChannels",
  editChannels: "permissions.editChannels", removeChannels: "permissions.removeChannels", deleteChannels: "permissions.deleteChannels",
  move: "permissions.move", mute: "permissions.mute",
  kick: "permissions.kick", ban: "permissions.ban", manageRoles: "permissions.manageRoles", manageInvitations: "permissions.manageInvitations",
  manageSettings: "permissions.manageSettings", manageEmojis: "permissions.manageEmojis", viewAdmin: "permissions.viewAdmin",
  attachFiles: "permissions.attachFiles", sendDirectMessages: "permissions.sendDirectMessages", shareScreen: "permissions.shareScreen",
  pinMessages: "permissions.pinMessages",
  useCamera: "permissions.useCamera", whisper: "permissions.whisper",
} as const;

/** Channel-scoped permissions, grouped as they appear in channel settings. */
export const channelPermissionGroups = [
  { label: "permissions.groups.accessAndVoice", permissions: ["join", "speak", "shareScreen", "useCamera", "whisper"] },
  { label: "permissions.groups.messaging", permissions: ["text", "attachFiles", "deleteChannels", "pinMessages"] },
  { label: "permissions.groups.moderation", permissions: ["mute"] },
] as const;

/**
 * Whether the signed-in account outranks a member whose highest role is `role`. A member without roles ranks below
 * every role, so anyone holding a role outranks them.
 */
export function outranks(snapshot: { lowerRoles?: readonly string[]; account: { roles?: readonly string[] } } | null | undefined, role: string | undefined) {
  if (!snapshot?.lowerRoles) return false;
  return role ? snapshot.lowerRoles.includes(role) : Boolean(snapshot.account.roles?.length);
}
