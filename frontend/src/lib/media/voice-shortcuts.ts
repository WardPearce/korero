export type VoicePresence = "muted" | "deafened" | "afk";

export const voiceShortcutGroups = [
  {
    label: "shortcuts.groups.microphone",
    field: "muted",
    actions: [
      { id: "mute", label: "shortcuts.actions.mute", value: true },
      { id: "unmute", label: "shortcuts.actions.unmute", value: false },
      { id: "toggleMute", label: "shortcuts.actions.toggleMute", value: undefined },
    ],
  },
  {
    label: "shortcuts.groups.playback",
    field: "deafened",
    actions: [
      { id: "deafen", label: "shortcuts.actions.deafen", value: true },
      { id: "undeafen", label: "shortcuts.actions.undeafen", value: false },
      { id: "toggleDeafen", label: "shortcuts.actions.toggleDeafen", value: undefined },
    ],
  },
  {
    label: "shortcuts.groups.away",
    field: "afk",
    actions: [
      { id: "goAfk", label: "shortcuts.actions.goAfk", value: true },
      { id: "returnFromAfk", label: "shortcuts.actions.returnFromAfk", value: false },
      { id: "toggleAfk", label: "shortcuts.actions.toggleAfk", value: undefined },
    ],
  },
] as const;

export const voiceShortcutActions = voiceShortcutGroups.flatMap(({ actions, field }) =>
  actions.map((action) => ({ ...action, field })));

export type VoiceShortcutId = (typeof voiceShortcutActions)[number]["id"];
