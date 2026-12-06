<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _, locale } from "#lib/i18n";
  import { timeOptions } from "#lib/time-format";
  import { Button, buttonVariants } from "#lib/components/ui/button/index.js";
  import * as DropdownMenu from "#lib/components/ui/dropdown-menu/index.js";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import { Input } from "#lib/components/ui/input/index.js";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import CustomEmojiManager from "./CustomEmojiManager.svelte";
  import VoiceBitrateField from "#lib/components/fields/VoiceBitrateField.svelte";
  import MotdEditor from "./MotdEditor.svelte";
  import { onMount, tick, untrack } from "svelte";
  import { Ellipsis, Search, Settings2, UserRoundPlus, X } from "@lucide/svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import ServerAuditLog from "./ServerAuditLog.svelte";
  import ServerMetrics from "./ServerMetrics.svelte";
  import { apiFor, messageFrom, requestError } from "#lib/connection/client";
  import { getWorkspace } from "#lib/workspace";
  import { banDurationOptions, banDurations, banPayload, type BanDuration } from "#lib/ban-duration";
  import { permissionDescriptions, permissionLabels as sharedPermissionLabels } from "#lib/permissions";
  import { roleName as catalogRoleName } from "#lib/roles";

  let { origin, title, permissions, bannerSupported, bannerImageUrl, extended, onclose }: {
    origin: string;
    title: string;
    permissions: string[];
    onclose: () => void;
    bannerSupported: boolean;
    bannerImageUrl: string | null;
    extended: boolean;
  } = $props();

  const workspace = getWorkspace();
  const adminId = $props.id();

  const tabs = [
    { id: "overview", label: "channelForm.overview", permission: "manageSettings" },
    { id: "users", label: "admin.tabs.users", permission: "manageRoles" },
    { id: "roles", label: "channelForm.roles", permission: "manageRoles" },
    { id: "metrics", label: "admin.tabs.metrics", permission: "viewAdmin" },
    { id: "audit", label: "audit.label", permission: "viewAdmin" },
    { id: "invitation", label: "audit.categories.invitation", permission: "manageInvitations" },
    { id: "emojis", label: "admin.tabs.emojis", permission: "manageEmojis" },
  ] as const;
  type Tab = typeof tabs[number]["id"];
  type Roles = Extract<Awaited<ReturnType<ReturnType<typeof apiFor>["admin"]["accounts"]["get"]>>["data"], { accounts: unknown }>;
  type RoleDefinition = Roles["customRoles"][number];
  type RoleTemplate = Pick<RoleDefinition, "name" | "permissions">;
  type Permission = RoleDefinition["permissions"][number];
  const permissionLabels: Record<Permission, string> = sharedPermissionLabels;
  const permissionGroups = [
    { label: "admin.groups.access", permissions: ["join", "bypassChannelPassword", "speak", "shareScreen", "useCamera", "whisper"] },
    { label: "permissions.groups.messaging", permissions: ["text", "attachFiles", "sendDirectMessages", "deleteChannels", "pinMessages"] },
    { label: "admin.groups.channels", permissions: ["createChannels", "editChannels", "removeChannels"] },
    { label: "permissions.groups.moderation", permissions: ["move", "mute", "grantTalkPower", "kick", "ban"] },
    { label: "permissions.groups.activities", permissions: ["startActivities", "joinActivities", "spectateActivities", "manageActivities"] },
    { label: "admin.groups.admin", permissions: ["manageRoles", "manageInvitations", "manageSettings", "manageEmojis", "viewAdmin"] },
  ] satisfies { label: string; permissions: Permission[] }[];
  const roleTemplates: RoleTemplate[] = $derived([
    { name: $_("admin.templates.listener"), permissions: ["join"] },
    { name: $_("admin.templates.textOnly"), permissions: ["join", "text"] },
    { name: $_("admin.templates.presenter"), permissions: ["join", "speak", "shareScreen", "useCamera"] },
    { name: $_("admin.templates.channelManager"), permissions: ["join", "speak", "text", "createChannels", "editChannels", "removeChannels", "move"] },
    { name: $_("admin.templates.invitationManager"), permissions: ["join", "manageInvitations"] },
  ]);
  type ServerPreferences = Extract<Awaited<ReturnType<ReturnType<typeof apiFor>["admin"]["preferences"]["get"]>>["data"], { motd: string }>;
  type InvitationList = Extract<Awaited<ReturnType<ReturnType<typeof apiFor>["admin"]["invitations"]["get"]>>["data"], { invitations: unknown }>;
  type Invitation = InvitationList["invitations"][number];
  type InvitationAnalytics = Extract<Awaited<ReturnType<ReturnType<typeof apiFor>["admin"]["invitations"]["analytics"]["get"]>>["data"], { inviters: unknown }>;
  let tab = $state<Tab>("roles");
  let availableTabs = $derived(tabs.filter(({ id, permission }) => permissions.includes(permission) &&
    (id === "overview" ? extended || bannerSupported : (id !== "audit" && id !== "metrics") || extended)));
  let busy = $state(false);
  let error = $state("");
  let notice = $state("");
  let members = $state.raw<Roles | null>(null);
  let pages = $state<(string | undefined)[]>([undefined]);
  let invitations = $state.raw<Invitation[] | null>(null);
  let invitationAnalytics = $state.raw<InvitationAnalytics | null>(null);
  let inviterNames = $derived(new Map(invitationAnalytics?.inviters.map(({ accountId, displayName }) => [accountId, displayName])));
  let totalInvitations = $derived(invitationAnalytics?.inviters.reduce((total, { invitations }) => total + invitations, 0) ?? 0);
  let totalInvitedJoins = $derived(invitationAnalytics?.inviters.reduce((total, { uses }) => total + uses, 0) ?? 0);
  let createdInvitation = $state.raw<{ id: string; url: string } | null>(null);
  let editedInvitation = $state.raw<Invitation | null>(null);
  let deletingInvitation = $state("");
  let invitationLimit = $state<number | undefined>(1);
  const expiryOptions = ["1 hour", "2 hours", "3 hours", "6 hours", "12 hours", "24 hours", "1 week", "3 months", "Never"] as const;
  const expiryLabels: Record<ExpiryOption, string> = {
    "1 hour": "ban.duration.hour1", "2 hours": "admin.expiry.hours2", "3 hours": "admin.expiry.hours3", "6 hours": "admin.expiry.hours6",
    "12 hours": "admin.expiry.hours12", "24 hours": "ban.duration.hours24", "1 week": "admin.expiry.week1", "3 months": "admin.expiry.months3", Never: "ban.duration.never",
  };
  const expirySelectOptions = $derived(expiryOptions.map((option) => ({ value: option, label: $_(expiryLabels[option]) })));
  type ExpiryOption = typeof expiryOptions[number];
  let invitationExpiry = $state<ExpiryOption>("24 hours");
  let originalExpiryChoice = $state<ExpiryOption>("24 hours");
  let expiryChanged = $derived(invitationExpiry !== originalExpiryChoice);
  let invitationChanged = $derived(editedInvitation && (
    invitationLimit !== (editedInvitation.usesLeft ?? undefined) || expiryChanged
  ));
  let bannerUrl = $state("");
  let savedBannerUrl = $state("");
  let bannerChanged = $derived(bannerSupported && bannerUrl.trim() !== savedBannerUrl);
  let roleEditing = $state(false);
  /** The ID of the role being edited; empty while creating one. */
  let editedRole = $state("");
  /** The edited role's saved name, permissions, mentionable and display settings, and what the caller may change. */
  let editedOriginal = $state.raw<{ name: string; permissions: Permission[]; mentionable: boolean; badgeHidden: boolean;
    talkPower: number | undefined; editable: boolean; renamable: boolean } | null>(null);
  let editingBadge = $state("");
  let badgeDraft = $state("");
  let banningAccount = $state("");
  let banDuration = $state<BanDuration>("never");
  let userEditorToFocus = "";
  let deletingRole = $state("");
  let roleName = $state("");
  let selectedTemplate = $state("");
  let rolePermissions = $state<Permission[]>([]);
  let roleMentionable = $state(false);
  let roleBadgeHidden = $state(false);
  /** Undefined on servers without talk power. */
  let roleTalkPower = $state<number>();
  const talkPowerSupported = $derived(members?.builtInRoles?.some((role) => role.talkPower !== undefined) ||
    members?.customRoles.some((role) => role.talkPower !== undefined));
  const roleDefaults = $derived(editedOriginal?.editable ? members?.builtInRoles?.find(({ id }) => id === editedRole)?.defaultPermissions : undefined);
  const editingDefaultRole = $derived(Boolean(editedRole && editedRole === members?.defaultRole));
  const templateOptions = $derived(roleTemplates.filter(({ permissions }) =>
    permissions.every((permission) => members?.assignablePermissions.includes(permission)))
    .map(({ name }) => ({ label: name, value: name })));
  /** A role's current name: from the definitions when the caller may see them, otherwise from the live catalog. */
  function nameOf(id: string) {
    return [...members?.builtInRoles ?? [], ...members?.customRoles ?? []].find((role) => role.id === id)?.name ??
      catalogRoleName(workspace.view.snapshot?.roles, id, $_("roles.unknown"));
  }
  const roleOptions = $derived((members?.roles ?? []).map((role) => ({ label: nameOf(role), value: role })));

  type RoleRow = RoleDefinition & { builtIn: boolean; editable: boolean; renamable: boolean; deletable: boolean };
  let roleSearch = $state("");
  let roleFilter = $state<Permission | "any">("any");
  /** Built-in roles first, in rank order, then custom roles in the order the server lists them. */
  const roleRows = $derived<RoleRow[]>(members ? [
    ...(members.builtInRoles ?? []).map((role) => ({ ...role, builtIn: true, renamable: role.renamable ?? false, deletable: false })),
    ...members.customRoles.map((role) => ({ ...role, builtIn: false, editable: true, renamable: role.renamable ?? false, deletable: extended })),
  ] : []);
  const visibleRoles = $derived.by(() => {
    const term = roleSearch.trim().toLocaleLowerCase();
    return roleRows.filter((role) => (!term || role.name.toLocaleLowerCase().includes(term)) &&
      (roleFilter === "any" || role.permissions.includes(roleFilter)));
  });
  const permissionFilterOptions = $derived([
    { value: "any" as const, label: $_("admin.anyPermission") },
    ...permissionGroups.flatMap(({ permissions }) => permissions)
      .filter((permission) => roleRows.some((role) => role.permissions.includes(permission)))
      .map((permission) => ({ value: permission, label: $_(permissionLabels[permission]) })),
  ]);
  const totalPermissions = $derived(Math.max(members?.assignablePermissions.length ?? 0,
    ...roleRows.map(({ permissions }) => permissions.length)));

  type UserStatus = "all" | "active" | "banned";
  let userSearch = $state("");
  let userRole = $state("any");
  let userStatus = $state<UserStatus>("all");
  let filterTimer: ReturnType<typeof setTimeout> | undefined;
  const usersFiltered = $derived(Boolean(userSearch.trim()) || userRole !== "any" || userStatus !== "all");
  const userRoleOptions = $derived([
    { value: "any", label: $_("admin.allRoles") },
    ...(members?.allRoles ?? members?.roles ?? []).map((role) => ({ value: role, label: nameOf(role) })),
  ]);
  const userStatusOptions: { value: UserStatus; label: string }[] = $derived([
    { value: "all", label: $_("admin.anyStatus") },
    { value: "active", label: $_("admin.notBanned") },
    { value: "banned", label: $_("admin.banned") },
  ]);
  let serverPreferences = $state.raw<ServerPreferences | null>(null);
  let motd = $state("");
  let motdHtml = $state("");
  const maxMotdLength = 1000;
  const motdTooLong = $derived(motd.trim().length > maxMotdLength);
  /** Servers from before formatted messages keep the message as plain text. */
  const motdFormatting = $derived(Boolean(serverPreferences && "motdHtml" in serverPreferences));
  let defaultRole = $state("");
  let voiceBitrate = $state<number | null>(null);
  let attachmentMiB = $state<number | undefined>();
  let afkTimeoutMinutes = $state<number | undefined>();
  let defaultRoleOptions = $derived([...new Set([...(serverPreferences?.defaultRoles ?? []), serverPreferences?.defaultRole ?? ""])]
    .filter(Boolean).map((role) => ({ value: role, label: nameOf(role) })));
  let preferencesChanged = $derived(serverPreferences && (motd.trim() !== serverPreferences.motd ||
    (motdFormatting && motdHtml !== (serverPreferences.motdHtml ?? "")) ||
    defaultRole !== serverPreferences.defaultRole || voiceBitrate !== serverPreferences.defaultAudioBitrate ||
    attachmentMiB !== serverPreferences.maxAttachmentMiB || afkTimeoutMinutes !== serverPreferences.afkTimeoutMinutes));
  let heading: HTMLHeadingElement;

  onMount(() => {
    heading.focus();
    if (availableTabs[0]) void selectTab(availableTabs[0].id);
    return () => clearTimeout(filterTimer);
  });

  function memberQuery(after: string | undefined) {
    return {
      after,
      search: userSearch.trim() || undefined,
      role: userRole === "any" ? undefined : userRole,
      status: userStatus === "all" ? undefined : userStatus,
    };
  }

  /** Reloads the first page with the current filters, waiting out any request already running. */
  function filterUsers(delay = 0) {
    clearTimeout(filterTimer);
    filterTimer = setTimeout(() => {
      if (busy) filterUsers(100);
      else void loadMembers([undefined]);
    }, delay);
  }

  function clearUserFilters() {
    userSearch = "";
    userRole = "any";
    userStatus = "all";
    filterUsers();
  }

  function expiryTimestamp(choice: ExpiryOption): number | null {
    if (choice === "Never") return null;
    const now = new Date();
    if (choice === "1 hour") return now.getTime() + 3600000;
    if (choice === "2 hours") return now.getTime() + 7200000;
    if (choice === "3 hours") return now.getTime() + 10800000;
    if (choice === "6 hours") return now.getTime() + 21600000;
    if (choice === "12 hours") return now.getTime() + 43200000;
    if (choice === "24 hours") return now.getTime() + 86400000;
    if (choice === "1 week") return now.getTime() + 604800000;
    now.setMonth(now.getMonth() + 3);
    return now.getTime();
  }

  async function run(work: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = "";
    notice = "";
    try { await work(); }
    catch (reason) { error = messageFrom(reason); }
    finally { busy = false; }
  }

  async function loadMembers(nextPages: (string | undefined)[]) {
    await run(async () => {
      const response = await apiFor(origin).admin.accounts.get({ query: memberQuery(nextPages.at(-1)) });
      if (response.error) throw requestError(response.error);
      if (!response.data || !("accounts" in response.data)) throw requestError({ value: response.data });
      members = response.data;
      pages = nextPages;
      editingBadge = "";
    });
  }

  /** Reloads the open page in the background, leaving notices and any badge being edited alone. */
  async function refreshMembers() {
    const response = await apiFor(origin).admin.accounts.get({ query: memberQuery(pages.at(-1)) });
    if (!response.error && response.data && "accounts" in response.data) members = response.data;
  }

  // The server bumps this whenever any account's roles change, including changes made elsewhere.
  const accountsRevision = $derived(workspace.view.snapshot?.accountsRevision);
  let seenAccountsRevision: number | undefined;
  $effect(() => {
    const revision = accountsRevision;
    if (revision === undefined || revision === seenAccountsRevision) return;
    const first = seenAccountsRevision === undefined;
    seenAccountsRevision = revision;
    untrack(() => {
      if (!first && members && (tab === "users" || tab === "roles")) void refreshMembers();
    });
  });

  async function selectTab(next: Tab) {
    if (busy) return;
    tab = next;
    error = "";
    notice = "";
    if (next === "overview") {
      bannerUrl = savedBannerUrl = bannerImageUrl ?? "";
      if (extended) await loadPreferences();
    }
    if (next === "roles" || next === "users") await loadMembers(pages);
    if (next === "invitation") await loadInvitations();
  }

  function heldRoles(account: Roles["accounts"][number]) {
    return account.roles ?? (account.role ? [account.role] : []);
  }
  /** Only roles below the caller can be removed; an account may be left with none. */
  function removable(account: Roles["accounts"][number], role: string) {
    return account.editable && !!members?.roles.includes(role);
  }

  async function changeRole(account: Roles["accounts"][number], role: string | undefined, add: boolean) {
    if (role === undefined || heldRoles(account).includes(role) === add) return;
    await run(async () => {
      const body = { accountId: account.id, role };
      const api = apiFor(origin).admin.accounts.roles;
      const response = add ? await api.post(body) : await api.delete(body);
      if (response.error) throw requestError(response.error);
      const roles = response.data.roles;
      if (members) {
        members = { ...members, accounts: members.accounts.map((row) => row.id === account.id ? { ...row, roles, role: roles[0] } : row) };
      }
      const label = nameOf(role);
      notice = add ? $_("admin.roleAdded", { name: account.displayName, role: label }) : $_("admin.roleRemoved", { name: account.displayName, role: label });
    });
  }

  function editBadge(account: Roles["accounts"][number]) {
    editingBadge = account.id;
    badgeDraft = account.badge ?? "";
  }

  async function focusUserEditor(event: Event) {
    if (!userEditorToFocus) return;
    event.preventDefault();
    const id = userEditorToFocus;
    userEditorToFocus = "";
    await tick();
    document.getElementById(id)?.focus();
  }

  async function toggleBan(account: Roles["accounts"][number]) {
    const banned = account.banned;
    await run(async () => {
      const seconds = banned ? undefined : banDurations[banDuration].seconds;
      const ok = await workspace.memberAction(banned
        ? { kind: "moderation.unban", payload: { accountId: account.id } }
        : { kind: "moderation.ban", payload: banPayload(account.id, banDuration) });
      if (!ok) throw new Error(workspace.actionError || (banned ? $_("admin.unbanError", { name: account.displayName }) : $_("admin.banError", { name: account.displayName })));
      if (members) {
        const bannedUntil = seconds === undefined ? null : Date.now() + seconds * 1000;
        members = { ...members, accounts: members.accounts.map((row) => row.id === account.id ? { ...row, banned: !banned, bannedUntil } : row) };
      }
      banningAccount = "";
      notice = banned ? $_("admin.unbannedNotice", { name: account.displayName }) : $_("admin.bannedNotice", { name: account.displayName });
    });
  }

  async function saveBadge(event: SubmitEvent, account: Roles["accounts"][number]) {
    event.preventDefault();
    await run(async () => {
      const response = await apiFor(origin).admin.badges.patch({ accountId: account.id, badge: badgeDraft.trim() || null });
      if (response.error) throw requestError(response.error);
      if (!response.data || !("badge" in response.data)) throw requestError({ value: response.data });
      const { badge } = response.data;
      if (members) {
        members = { ...members, accounts: members.accounts.map((row) => row.id === account.id ? { ...row, badge } : row) };
      }
      editingBadge = "";
      notice = badge ? $_("admin.badgeSaved", { name: account.displayName }) : $_("admin.badgeRemoved", { name: account.displayName });
    });
  }

  function editRole(role?: RoleRow) {
    deletingRole = "";
    selectedTemplate = "";
    editedRole = role?.id ?? "";
    editedOriginal = role ? { name: role.name, permissions: [...role.permissions], mentionable: role.mentionable,
      badgeHidden: role.badgeHidden, talkPower: role.talkPower, editable: role.editable, renamable: role.renamable } : null;
    roleName = role?.name ?? "";
    rolePermissions = [...role?.permissions ?? []];
    roleMentionable = role?.mentionable ?? false;
    roleBadgeHidden = role?.badgeHidden ?? false;
    roleTalkPower = role ? role.talkPower : 0;
    roleEditing = true;
  }

  function applyRoleTemplate(name: string) {
    const template = roleTemplates.find((role) => role.name === name);
    if (!template) return;
    selectedTemplate = name;
    roleName = template.name;
    rolePermissions = [...template.permissions];
  }

  function deleteRole(id: string) {
    const name = nameOf(id);
    void run(async () => {
      const response = await apiFor(origin).admin.roles.definition.delete({ id });
      if (response.error) throw requestError(response.error);
      if (members) members = { ...members, roles: members.roles.filter((role) => role !== id),
        allRoles: members.allRoles.filter((role) => role !== id), customRoles: members.customRoles.filter((role) => role.id !== id) };
      deletingRole = "";
      notice = $_("admin.deletedRole", { name });
    });
  }

  function applyPreferences(preferences: ServerPreferences) {
    serverPreferences = preferences;
    motd = preferences.motd;
    motdHtml = preferences.motdHtml ?? "";
    defaultRole = preferences.defaultRole;
    voiceBitrate = preferences.defaultAudioBitrate;
    attachmentMiB = preferences.maxAttachmentMiB;
    afkTimeoutMinutes = preferences.afkTimeoutMinutes;
  }

  function loadPreferences() {
    return run(async () => {
      const response = await apiFor(origin).admin.preferences.get();
      if (response.error) throw requestError(response.error);
      if (!response.data || !("motd" in response.data)) throw requestError({ value: response.data });
      applyPreferences(response.data);
    });
  }

  function saveSettings(event: SubmitEvent) {
    event.preventDefault();
    const current = serverPreferences;
    const savePreferences = Boolean(current && preferencesChanged);
    const saveBanner = bannerChanged;
    if (!savePreferences && !saveBanner) return;
    if (savePreferences && motdTooLong) {
      notice = $_("admin.motdTooLong", { max: maxMotdLength });
      return;
    }
    void run(async () => {
      if (current && savePreferences) {
        const motdChanged = motd.trim() !== current.motd || (motdFormatting && motdHtml !== (current.motdHtml ?? ""));
        const response = await apiFor(origin).admin.preferences.patch({
          motd: motdChanged ? motd.trim() : undefined,
          motdHtml: motdChanged && motdFormatting ? motdHtml : undefined,
          defaultRole: defaultRole === current.defaultRole ? undefined : defaultRole,
          defaultAudioBitrate: voiceBitrate === current.defaultAudioBitrate ? undefined : voiceBitrate,
          maxAttachmentMiB: attachmentMiB === current.maxAttachmentMiB ? undefined : attachmentMiB,
          afkTimeoutMinutes: afkTimeoutMinutes === current.afkTimeoutMinutes ? undefined : afkTimeoutMinutes,
        });
        if (response.error) throw requestError(response.error);
        if (!response.data || !("motd" in response.data)) throw requestError({ value: response.data });
        applyPreferences(response.data);
      }
      if (saveBanner) {
        const response = await apiFor(origin).admin.banner.patch({ bannerImageUrl: bannerUrl.trim() || null });
        if (response.error) throw requestError(response.error);
        if (!response.data || !("bannerImageUrl" in response.data)) throw requestError({ value: response.data });
        bannerUrl = savedBannerUrl = response.data.bannerImageUrl ?? "";
      }
      notice = $_("admin.saved");
    });
  }

  function setRolePermission(permission: Permission, checked: boolean) {
    if (checked === rolePermissions.includes(permission)) return;
    rolePermissions = checked
      ? [...rolePermissions, permission]
      : rolePermissions.filter((selected) => selected !== permission);
  }

  /** Sends only what changed when editing, so a rename alone needs no permission to edit grants. */
  function roleChanges(original: NonNullable<typeof editedOriginal>) {
    const name = roleName.trim();
    const samePermissions = rolePermissions.length === original.permissions.length &&
      rolePermissions.every((permission) => original.permissions.includes(permission));
    return {
      id: editedRole,
      ...original.renamable && name !== original.name ? { name } : {},
      ...original.renamable && roleBadgeHidden !== original.badgeHidden ? { badgeHidden: roleBadgeHidden } : {},
      ...original.editable && !samePermissions ? { permissions: rolePermissions } : {},
      ...original.editable && roleMentionable !== original.mentionable ? { mentionable: roleMentionable } : {},
      ...roleTalkPower !== undefined && original.talkPower !== undefined && roleTalkPower !== original.talkPower
        ? { talkPower: roleTalkPower } : {},
    };
  }

  function saveRole(event: SubmitEvent) {
    event.preventDefault();
    void run(async () => {
      const api = apiFor(origin).admin.roles;
      const response = editedRole && editedOriginal ? await api.definition.patch(roleChanges(editedOriginal))
        : await api.post({ name: roleName.trim(), permissions: rolePermissions, mentionable: roleMentionable,
          badgeHidden: roleBadgeHidden, ...talkPowerSupported && roleTalkPower ? { talkPower: roleTalkPower } : {} });
      if (response.error) throw requestError(response.error);
      if (!response.data || !("id" in response.data)) throw requestError({ value: response.data });
      const role = response.data;
      if (members) {
        const builtInRoles = members.builtInRoles ?? [];
        const isBuiltIn = builtInRoles.some(({ id }) => id === role.id);
        const update = <T extends RoleDefinition>(item: T): T => item.id === role.id
          ? { ...item, name: role.name, permissions: role.permissions, mentionable: role.mentionable,
            badgeHidden: role.badgeHidden, talkPower: role.talkPower } : item;
        members = {
          ...members,
          roles: editedRole ? members.roles : [...members.roles, role.id],
          allRoles: editedRole ? members.allRoles : [...members.allRoles, role.id],
          builtInRoles: builtInRoles.map(update),
          customRoles: isBuiltIn ? members.customRoles :
            editedRole ? members.customRoles.map(update) : [...members.customRoles, { ...role, renamable: true }],
        };
      }
      roleEditing = false;
      notice = editedRole ? $_("admin.roleUpdated", { name: role.name }) : $_("admin.roleCreated", { name: role.name });
    });
  }

  async function fetchInvitations() {
    const api = apiFor(origin).admin.invitations;
    const [response, analytics] = await Promise.all([api.get(), api.analytics.get()]);
    if (response.error) throw requestError(response.error);
    if (!response.data || !("invitations" in response.data)) throw requestError({ value: response.data });
    if (analytics.error) throw requestError(analytics.error);
    if (!analytics.data || !("inviters" in analytics.data)) throw requestError({ value: analytics.data });
    invitations = response.data.invitations;
    invitationAnalytics = analytics.data;
  }

  function loadInvitations() {
    return run(fetchInvitations);
  }

  function editInvitation(invitation: Invitation | null) {
    editedInvitation = invitation;
    deletingInvitation = "";
    invitationLimit = invitation ? invitation.usesLeft ?? undefined : 1;
    const expiresAt = invitation?.expiresAt;
    const match = expiresAt === null ? "Never" : expiresAt === undefined ? "24 hours" : expiryOptions.slice(0, -1).find((option) => Math.abs((expiryTimestamp(option) ?? 0) - expiresAt) < 60000) ?? "24 hours";
    invitationExpiry = match;
    originalExpiryChoice = match;
  }

  function saveInvitation(event: SubmitEvent) {
    event.preventDefault();
    const editing = editedInvitation;
    if (editing && !invitationChanged) return;
    void run(async () => {
      const expiresAt = expiryChanged ? expiryTimestamp(invitationExpiry) : undefined;
      if (expiryChanged && expiresAt !== undefined && expiresAt !== null && (!Number.isFinite(expiresAt) || expiresAt <= Date.now())) {
        throw new Error($_("admin.futureExpiry"));
      }
      const api = apiFor(origin).admin.invitations;
      if (editing) {
        const response = await api({ id: editing.id }).patch({
          expiresAt: expiryChanged ? expiresAt ?? null : undefined,
          usesLeft: invitationLimit !== (editing.usesLeft ?? undefined) ? invitationLimit ?? null : undefined,
        });
        if (response.error) throw requestError(response.error);
        const updated = response.data;
        if (!updated || !("id" in updated)) throw requestError({ value: updated });
        invitations = invitations?.map((row) => row.id === updated.id ? updated : row) ?? null;
        editInvitation(null);
        return;
      }
      const response = await api.post({ expiresAt: expiresAt ?? undefined, uses: invitationLimit });
      if (response.error) throw requestError(response.error);
      if (!response.data || !("token" in response.data)) throw requestError({ value: response.data });
      const { id, token } = response.data;
      createdInvitation = { id, url: `${origin}#${token}` };
      await fetchInvitations();
    });
  }

  function deleteInvitation(id: string) {
    void run(async () => {
      const response = await apiFor(origin).admin.invitations({ id }).delete();
      if (response.error) throw requestError(response.error);
      invitations = invitations?.filter((row) => row.id !== id) ?? null;
      if (createdInvitation?.id === id) createdInvitation = null;
      if (editedInvitation?.id === id) editInvitation(null);
      deletingInvitation = "";
    });
  }

  function copyInvitation(url: string) {
    void run(async () => {
      try {
        await navigator.clipboard.writeText(url);
      } catch {
        throw new Error($_("admin.copyError"));
      }
    });
  }

  function invitationStatus(invitation: Invitation) {
    if (invitation.expiresAt !== null && invitation.expiresAt <= Date.now()) return $_("admin.status.expired");
    if (invitation.usesLeft === 0) return $_("admin.status.exhausted");
    return $_("admin.status.active");
  }
</script>

{#snippet analyticsEmpty(title: string, hint: string)}
  <div class="analytics-empty">
    <UserRoundPlus size={20} aria-hidden="true" />
    <strong>{title}</strong>
    <p class="field-hint">{hint}</p>
  </div>
{/snippet}

{#snippet panelHeading(title: string, hint: string)}
  <div class="panel-heading"><div><h3>{title}</h3><p class="field-hint">{hint}</p></div></div>
{/snippet}

<header class="workspace-header">
  <div class="heading-icon"><Settings2 size={19} aria-hidden="true" /></div>
  <div class="flex-content">
    <div class="breadcrumb truncate">{title}</div>
    <h2 bind:this={heading} tabindex="-1">{$_("channelPane.serverSettings")}</h2>
  </div>
  <IconButton label={$_("admin.backToChat")} disabled={busy} onclick={onclose}><X size={18} aria-hidden="true" /></IconButton>
</header>

<div class="workspace">
  <div class="server-admin">
    <div class="admin-tabs" aria-label={$_("admin.sections")}>
      {#each availableTabs as section (section.id)}
        <Button variant="outline" aria-pressed={tab === section.id} disabled={busy} onclick={() => selectTab(section.id)}>
          {$_(section.label)}
        </Button>
      {/each}
    </div>
    {#if error}<p class="form-error" role="alert">{error}</p>{/if}
    {#if notice}<p class="field-hint" role="status">{notice}</p>{/if}
    {#if busy}<p class="field-hint" role="status">{$_("admin.working")}</p>{/if}

    {#if tab === "overview" && permissions.includes("manageSettings") && (extended || bannerSupported)}
      {#if extended && !serverPreferences && !busy}
        <Button variant="outline" onclick={loadPreferences}>{$_("admin.loadSettings")}</Button>
      {/if}
      {#if (extended && serverPreferences) || bannerSupported}
        <form class="dialog-form admin-form" onsubmit={saveSettings}>
          {#if extended && serverPreferences}
            <section class="admin-panel">
              {@render panelHeading($_("settings.general.title"), $_("admin.generalHint"))}
              <div class="motd-field">
                <span>{$_("server.motd.label")}</span>
                <MotdEditor bind:text={motd} bind:html={motdHtml} disabled={busy} />
              </div>
              {#if motdTooLong}
                <p class="field-hint motd-limit" role="status">{$_("admin.motdTooLong", { max: maxMotdLength })}</p>
              {/if}
              <p class="field-hint">{$_("admin.motdHint")}{#if !motdFormatting} {$_("admin.motdPlain")}{/if}</p>
              <SelectField label={$_("admin.defaultRole")} options={defaultRoleOptions} bind:value={defaultRole}
                disabled={busy || !serverPreferences.canSetDefaultRole || defaultRoleOptions.length < 2} />
              <p class="field-hint">{$_("admin.defaultRoleHint")}</p>
            </section>
            <section class="admin-panel">
              {@render panelHeading($_("admin.voiceAndChat"), $_("admin.voiceAndChatHint"))}
              {#if serverPreferences.audioBitrateLocked}
                <VoiceBitrateField label={$_("admin.defaultBitrate")} defaultLabel={$_("audit.serverConfiguration")}
                  defaultBitrate={serverPreferences.configuredAudioBitrate} value={null} disabled />
              {:else}
                <VoiceBitrateField label={$_("admin.defaultBitrate")} defaultLabel={$_("audit.serverConfiguration")}
                  defaultBitrate={serverPreferences.configuredAudioBitrate} savedBitrate={serverPreferences.defaultAudioBitrate}
                  bind:value={voiceBitrate} disabled={busy} />
              {/if}
              <p class="field-hint">{serverPreferences.audioBitrateLocked ? $_("admin.bitrateLocked") :
                $_("admin.bitrateInherit")}</p>
              {#if serverPreferences.maxSupportedAttachmentMiB !== undefined}
                <label>{$_("admin.maxAttachment")}
                  <Input type="number" min="1" max={serverPreferences.maxSupportedAttachmentMiB} step="1" required
                    disabled={busy} bind:value={attachmentMiB} />
                </label>
              {/if}
              {#if serverPreferences.afkTimeoutMinutes !== undefined}
                <label>{$_("admin.afkTimeout")}
                  <Input type="number" min="0" max={serverPreferences.maxAfkTimeoutMinutes} step="1" required
                    disabled={busy} bind:value={afkTimeoutMinutes} />
                </label>
                <p class="field-hint">{$_("admin.afkTimeoutHint")}</p>
              {/if}
            </section>
          {/if}
          {#if bannerSupported}
            <section class="admin-panel">
              {@render panelHeading($_("settings.appearance.title"), $_("admin.appearanceHint"))}
              <label>{$_("admin.banner")}<Input type="url" pattern="https://.+" maxlength={512} placeholder="https://example.com/banner.jpg"
                disabled={busy} bind:value={bannerUrl} /></label>
              <p class="field-hint">{$_("admin.bannerClear")}</p>
            </section>
          {/if}
          <div class="dialog-actions">
            <Button variant="default" type="submit" disabled={busy || (!preferencesChanged && !bannerChanged)}>{$_("admin.saveSettings")}</Button>
          </div>
        </form>
      {/if}
    {:else if tab === "emojis" && permissions.includes("manageEmojis")}
      <CustomEmojiManager {origin} />
    {:else if tab === "metrics" && extended && permissions.includes("viewAdmin")}
      <ServerMetrics {origin} />
    {:else if tab === "audit" && extended && permissions.includes("viewAdmin")}
      <ServerAuditLog {origin} />
    {:else if tab === "roles" && permissions.includes("manageRoles")}
      {#if members}
        {#if members.canDefineRoles}
          {#if !roleEditing}
            <div class="admin-toolbar">
              <label class="search-field">
                <span class="sr-only">{$_("admin.searchRoles")}</span>
                <Search size={16} aria-hidden="true" />
                <Input type="search" placeholder={$_("admin.searchRoles")} bind:value={roleSearch} />
              </label>
              <SelectField label={$_("admin.filterRoles")} hideLabel options={permissionFilterOptions}
                bind:value={roleFilter} />
            </div>
          {/if}
          <section class="admin-panel" aria-label={$_("admin.roleDefinitions")}>
            {#if roleEditing}
              {@const grantsEditable = !editedOriginal || editedOriginal.editable}
              {@render panelHeading(editedOriginal ? $_("admin.editRole", { name: editedOriginal.name }) : $_("admin.createRoleTitle"),
                editedOriginal ? $_(grantsEditable ? "admin.editRoleHint" : "admin.renameRoleHint") : $_("admin.createRoleHint"))}
              <form class="dialog-form" onsubmit={saveRole}>
                {#if !editedOriginal}
                  <SelectField label={$_("admin.template")} placeholder={$_("admin.templatePlaceholder")} options={templateOptions}
                    disabled={busy} bind:value={() => selectedTemplate, applyRoleTemplate} />
                {/if}
                {#if !editedOriginal || editedOriginal.renamable}
                  <label>{$_("admin.roleName")}<Input required maxlength={80} disabled={busy} bind:value={roleName} /></label>
                  <Checkbox label={$_("admin.badgeHidden")} disabled={busy} bind:checked={roleBadgeHidden} />
                  <p class="field-hint">{$_("admin.badgeHiddenHint")}</p>
                {/if}
                {#if talkPowerSupported && (!editedOriginal || editedOriginal.editable || editedOriginal.renamable)}
                  <label>{$_("admin.talkPower")}
                    <Input type="number" min="0" max="1000" step="1" required disabled={busy} bind:value={roleTalkPower} />
                  </label>
                  <p class="field-hint">{$_("admin.talkPowerHint")}</p>
                {/if}
                {#if grantsEditable}
                {#if editingDefaultRole}
                  <p class="field-hint">{$_("admin.defaultRoleLimit")}</p>
                {/if}
                {#if members.assignablePermissions.includes("shareScreen")}
                  <p class="field-hint">{$_("admin.dependencies")}</p>
                {/if}
                <Checkbox label={$_("admin.mentionable")} disabled={busy} bind:checked={roleMentionable} />
                <p class="field-hint">{$_("admin.mentionableHint")}</p>
                <div class="permission-groups">
                  {#each permissionGroups as group (group.label)}
                    {@const options = group.permissions.filter((permission) => members?.assignablePermissions.includes(permission))}
                    {#if options.length}
                      <fieldset class="permission-group" disabled={busy}>
                        <legend>{$_(group.label)}</legend>
                        {#each options as permission (permission)}
                          <Checkbox label={$_(permissionLabels[permission])}
                            disabled={busy || (editingDefaultRole && !members.registrationPermissions?.includes(permission))}
                            bind:checked={() => rolePermissions.includes(permission), (checked) => setRolePermission(permission, checked)} />
                          {#if permissionDescriptions[permission]}<p class="field-hint permission-hint">{$_(permissionDescriptions[permission])}</p>{/if}
                        {/each}
                      </fieldset>
                    {/if}
                  {/each}
                </div>
                {/if}
                <div class="dialog-actions">
                  {#if roleDefaults}
                    <Button variant="outline" type="button" disabled={busy}
                      onclick={() => { rolePermissions = [...roleDefaults]; }}>{$_("admin.restoreDefaults")}</Button>
                  {/if}
                  <Button variant="outline" type="button" disabled={busy} onclick={() => { roleEditing = false; }}>{$_("common.cancel")}</Button>
                  <Button variant="default" type="submit" disabled={busy}>{editedRole ? $_("admin.saveRole") : $_("admin.createRole")}</Button>
                </div>
              </form>
            {:else}
              <div class="panel-heading">
                <h3>{$_("channelForm.roles")}</h3>
                <div class="panel-heading-actions">
                  <Tooltip text={$_("channelForm.roles")}>{#snippet child({ props })}<span {...props} class="panel-count">{roleRows.length}</span>{/snippet}</Tooltip>
                  <Button variant="outline" disabled={busy} onclick={() => editRole()}>{$_("admin.createRole")}</Button>
                </div>
              </div>
              {#if visibleRoles.length < roleRows.length}
                <p class="field-hint" role="status">{$_("admin.showingRoles", { shown: visibleRoles.length, total: roleRows.length })}</p>
              {/if}
              {#if visibleRoles.length}
                <ul class="admin-members">
                  {#each visibleRoles as role (role.id)}
                    <li>
                      <div class="shrinkable role-summary">
                        <div class="role-title">
                          <Tooltip text={role.name}>{#snippet child({ props })}<strong {...props} class="truncate">{role.name}</strong>{/snippet}</Tooltip>
                          <span class="member-badge">{role.builtIn ? $_("admin.builtIn") : $_("admin.custom")}</span>
                          {#if members.defaultRole === role.id}<span class="member-badge member-role">{$_("admin.default")}</span>{/if}
                        </div>
                        <p class="field-hint">
                          {role.permissions.length === totalPermissions ? $_("admin.allPermissions") :
                            $_("admin.somePermissions", { count: role.permissions.length, total: totalPermissions })}
                          {#if roleFilter !== "any"} · {$_("admin.includes", { permission: $_(permissionLabels[roleFilter]).toLocaleLowerCase($locale) })}{/if}
                        </p>
                      </div>
                      <div class="dialog-actions">
                        {#if deletingRole === role.id}
                          <Button variant="outline" disabled={busy} onclick={() => { deletingRole = ""; }}>{$_("common.cancel")}</Button>
                          <Button variant="destructive" disabled={busy} onclick={() => deleteRole(role.id)}>{$_("admin.confirmDelete")}</Button>
                        {:else}
                          {#if role.editable}
                            <Button variant="outline" aria-label={$_("admin.editPermissionsFor", { name: role.name })} disabled={busy} onclick={() => editRole(role)}>{$_("common.edit")}</Button>
                          {:else if role.renamable}
                            <Button variant="outline" aria-label={$_("admin.renameRoleFor", { name: role.name })} disabled={busy} onclick={() => editRole(role)}>{$_("admin.rename")}</Button>
                          {:else}
                            <span class="field-hint">{$_("admin.notEditable")}</span>
                          {/if}
                          {#if role.deletable}
                            <Button variant="outline" aria-label={$_("admin.deleteNamed", { name: role.name })} disabled={busy} onclick={() => { deletingRole = role.id; }}>{$_("common.delete")}</Button>
                          {/if}
                        {/if}
                      </div>
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="field-hint">{$_("admin.noRolesMatch")}</p>
              {/if}
            {/if}
          </section>
        {:else}
          <section class="admin-panel">
            {@render panelHeading($_("channelForm.roles"), $_("admin.rolesReadOnly"))}
          </section>
        {/if}
      {:else if !busy}
        <Button variant="outline" onclick={() => loadMembers(pages)}>{$_("admin.loadRoles")}</Button>
      {/if}
    {:else if tab === "users" && permissions.includes("manageRoles")}
      <section class="admin-panel users-panel" aria-label={$_("admin.tabs.users")}>
        <div class="panel-heading">
          <div class="users-heading">
            <h3>{$_("admin.tabs.users")}</h3>
            {#if members}<Tooltip text={$_("admin.usersOnPage")}>{#snippet child({ props })}<span {...props} class="panel-count">{members?.accounts.length}{members?.next ? "+" : ""}</span>{/snippet}</Tooltip>{/if}
          </div>
          {#if usersFiltered}
            <Button variant="ghost" onclick={clearUserFilters}>{$_("admin.clearFilters")}</Button>
          {/if}
        </div>
        <div class="user-filters">
          <label class="search-field">
            <span class="sr-only">{$_("admin.searchUsers")}</span>
            <Search size={16} aria-hidden="true" />
            <Input type="search" placeholder={$_("admin.searchUsersPlaceholder")} maxlength={100}
              bind:value={userSearch} oninput={() => filterUsers(250)} />
          </label>
          <SelectField label={$_("admin.filterUsersRole")} hideLabel options={userRoleOptions} disabled={!members}
            bind:value={() => userRole, (role) => { if (role === userRole) return; userRole = role; filterUsers(); }} />
          <SelectField label={$_("admin.filterUsersBan")} hideLabel options={userStatusOptions} disabled={!members}
            bind:value={() => userStatus, (status) => { if (status === userStatus) return; userStatus = status; filterUsers(); }} />
        </div>
        {#if members}
          {#if members.accounts.length}
            <ul class="admin-members user-list">
              {#each members.accounts as account (account.id)}
                {@const addable = account.editable ? roleOptions.filter(({ value }) => !heldRoles(account).includes(value)) : []}
                {@const canEditBadge = (account.badgeEditable ?? account.editable) && account.badge !== undefined}
                {@const badgeEditorId = `${adminId}-badge-${account.id}`}
                {@const banEditorId = `${adminId}-ban-${account.id}`}
                <li>
                  <div class="user-identity">
                    <Avatar name={account.displayName} accountId={account.id} />
                    <div class="user-details">
                      <div class="role-title">
                        <strong>{account.displayName}</strong>
                        {#if account.badge}<span class="member-badge">{account.badge}</span>{/if}
                        {#if account.banned}
                          <Tooltip text={account.bannedUntil ? $_("admin.bannedUntil", { date: new Date(account.bannedUntil).toLocaleString($locale, $timeOptions) }) : $_("admin.bannedForever")}>{#snippet child({ props })}
                            <span {...props} class="member-badge banned-tag">
                              {account.bannedUntil ? $_("admin.bannedUntil", { date: new Date(account.bannedUntil).toLocaleDateString($locale) }) : $_("admin.banned")}
                            </span>
                          {/snippet}</Tooltip>
                        {/if}
                      </div>
                      <small class="field-hint account-id">{account.id}</small>
                    </div>
                  </div>
                  <div class="role-chips user-roles" role="group" aria-label={$_("admin.rolesFor", { name: account.displayName })}>
                    {#each heldRoles(account) as role (role)}
                      <span class="member-badge member-role role-chip">
                        {nameOf(role)}
                        {#if removable(account, role)}
                          <Tooltip text={$_("admin.removeRole", { role: nameOf(role) })}>{#snippet child({ props })}
                            <button {...props} type="button" class="role-chip-remove" disabled={busy}
                              aria-label={$_("admin.removeRoleFrom", { role: nameOf(role), name: account.displayName })}
                              onclick={() => void changeRole(account, role, false)}><X /></button>
                          {/snippet}</Tooltip>
                        {/if}
                      </span>
                    {/each}
                    {#if addable.length}
                      <div class="add-role">
                        <SelectField label={$_("admin.addRoleFor", { name: account.displayName, id: account.id })} hideLabel placeholder={$_("admin.addRole")}
                          options={addable} disabled={busy}
                          bind:value={() => undefined, (role) => void changeRole(account, role, true)} />
                      </div>
                    {/if}
                  </div>
                  {#if canEditBadge || account.bannable}
                    <div class="user-actions">
                      <DropdownMenu.Root>
                        <DropdownMenu.Trigger aria-label={$_("admin.actionsFor", { name: account.displayName })} disabled={busy}
                          class={buttonVariants({ variant: "outline", size: "icon", class: "size-11" })}>
                          <Ellipsis aria-hidden="true" />
                        </DropdownMenu.Trigger>
                        <DropdownMenu.Content align="end" class="w-auto" onCloseAutoFocus={focusUserEditor}>
                          {#if canEditBadge}
                            <DropdownMenu.Item class="min-h-11 px-3" disabled={editingBadge === account.id}
                              onSelect={() => { editBadge(account); userEditorToFocus = badgeEditorId; }}>
                              {account.badge ? $_("admin.editBadge") : $_("admin.setBadge")}
                            </DropdownMenu.Item>
                          {/if}
                          {#if account.bannable}
                            <DropdownMenu.Item class="min-h-11 px-3" variant={account.banned ? "default" : "destructive"}
                              disabled={banningAccount === account.id}
                              onSelect={() => { banningAccount = account.id; banDuration = "never"; userEditorToFocus = banEditorId; }}>
                              {account.banned ? $_("admin.unban") : $_("admin.ban")}
                            </DropdownMenu.Item>
                          {/if}
                        </DropdownMenu.Content>
                      </DropdownMenu.Root>
                    </div>
                  {/if}
                  {#if canEditBadge && editingBadge === account.id}
                    <form id={badgeEditorId} class="user-panel" aria-label={$_("admin.badgeFor", { name: account.displayName })} tabindex="-1"
                      onsubmit={(event) => saveBadge(event, account)}>
                      <label>{$_("admin.badgeFor", { name: account.displayName })}<Input bind:value={badgeDraft} maxlength={32} disabled={busy} /></label>
                      <p class="field-hint">{$_("admin.badgeClear")}</p>
                      <div class="dialog-actions">
                        <Button variant="outline" type="button" disabled={busy} onclick={() => { editingBadge = ""; }}>{$_("common.cancel")}</Button>
                        <Button type="submit" disabled={busy || (badgeDraft.trim() || null) === account.badge}>{$_("admin.saveBadge")}</Button>
                      </div>
                    </form>
                  {/if}
                  {#if account.bannable && banningAccount === account.id}
                    <div id={banEditorId} class="user-panel" role="group" tabindex="-1"
                      aria-label={account.banned ? $_("admin.unbanNamed", { name: account.displayName }) : $_("admin.banNamed", { name: account.displayName })}>
                      {#if account.banned}
                        <p>{$_("admin.allowAgain", { name: account.displayName })}</p>
                      {:else}
                        <SelectField label={$_("admin.banFor", { name: account.displayName })} options={banDurationOptions.map((option) => ({ ...option, label: $_(option.label) }))} disabled={busy} bind:value={banDuration} />
                        <p class="field-hint">{$_("admin.banHint")}</p>
                      {/if}
                      <div class="dialog-actions">
                        <Button variant="outline" disabled={busy} onclick={() => { banningAccount = ""; }}>{$_("common.cancel")}</Button>
                        <Button variant={account.banned ? "default" : "destructive"} disabled={busy} onclick={() => toggleBan(account)}>
                          {account.banned ? $_("admin.confirmUnban") : $_("admin.confirmBan")}
                        </Button>
                      </div>
                    </div>
                  {/if}
                </li>
              {/each}
            </ul>
          {:else}
            <p class="field-hint user-empty">{usersFiltered ? $_("admin.noUsersMatch") : $_("admin.noUsers")}</p>
          {/if}
          {#if pages.length > 1 || members.next}
            <nav class="user-pagination" aria-label={$_("admin.userPages")}>
              <Button variant="outline" disabled={busy || pages.length < 2} onclick={() => loadMembers(pages.slice(0, -1))}>{$_("common.previous")}</Button>
              <span class="field-hint">{$_("admin.page", { page: pages.length })}</span>
              <Button variant="outline" disabled={busy || !members.next} onclick={() => loadMembers([...pages, members?.next ?? undefined])}>{$_("common.next")}</Button>
            </nav>
          {/if}
        {:else if !busy}
          <Button variant="outline" class="fit-action" onclick={() => loadMembers(pages)}>{$_("admin.loadUsers")}</Button>
        {/if}
      </section>
    {:else if tab === "invitation" && permissions.includes("manageInvitations")}
      <form class="dialog-form" onsubmit={saveInvitation}>
        <section class="admin-panel">
        {@render panelHeading(editedInvitation ? $_("admin.editInvitation", { id: editedInvitation.id.slice(0, 8) }) : $_("admin.createInvitationTitle"),
          $_("admin.invitationHint"))}
        <label>{editedInvitation ? $_("admin.remainingUses") : $_("admin.useLimit")}
          <Input type="number" min={editedInvitation ? 0 : 1} max="10000" placeholder={$_("admin.unlimited")} disabled={busy} bind:value={invitationLimit} />
        </label>
        <SelectField label={$_("admin.expiresAfter")} options={expirySelectOptions} disabled={busy} bind:value={invitationExpiry} />
        <p class="field-hint">{$_("admin.limitHint")}</p>
        <div class="dialog-actions">
          {#if editedInvitation}
            <Button variant="outline" type="button" disabled={busy} onclick={() => editInvitation(null)}>{$_("common.cancel")}</Button>
          {/if}
          <Button variant="default" type="submit"
            disabled={busy || Boolean(editedInvitation && !invitationChanged)}>
            {editedInvitation ? $_("common.saveChanges") : $_("admin.createInvitation")}
          </Button>
        </div>
        </section>
      </form>
      {#if createdInvitation}
        {@const url = createdInvitation.url}
        <div class="dialog-form invite-link">
          <label>{$_("admin.invitationLink")}<Input value={url} readonly /></label>
          <p class="field-hint">{$_("admin.copyHint")}</p>
          <Button variant="outline" class="fit-action" disabled={busy} onclick={() => copyInvitation(url)}>{$_("admin.copyLink")}</Button>
        </div>
      {/if}
      <section class="admin-panel"><div class="panel-heading"><div><h3>{$_("admin.existingInvitations")}</h3></div><span class="panel-count">{invitations?.length ?? 0}</span></div>
      {#if invitations?.length}
        <ul class="admin-members">
          {#each invitations as invitation (invitation.id)}
            {@const label = $_("admin.invitation", { id: invitation.id.slice(0, 8) })}
            <li>
              <div>
                <strong>{label}</strong>
                <p class="field-hint">
                  {invitationStatus(invitation)} · {$_("admin.joined", { count: invitation.uses })}
                  · {invitation.usesLeft === null ? $_("admin.unlimitedUses") : $_("admin.remaining", { count: invitation.usesLeft })}
                  · {invitation.expiresAt === null ? $_("admin.noExpiration") : new Date(invitation.expiresAt).toLocaleString($locale, $timeOptions)}
                </p>
                {#if inviterNames.has(invitation.createdBy)}
                  <p class="field-hint">{$_("admin.createdBy", { name: inviterNames.get(invitation.createdBy) })}</p>
                {/if}
              </div>
              <div class="dialog-actions">
                {#if deletingInvitation === invitation.id}
                  <Button variant="outline" disabled={busy} onclick={() => { deletingInvitation = ""; }}>{$_("common.cancel")}</Button>
                  <Button variant="default" disabled={busy} onclick={() => deleteInvitation(invitation.id)}>{$_("admin.confirmDelete")}</Button>
                {:else}
                  <Button variant="outline" aria-label={$_("admin.editNamed", { name: label.toLocaleLowerCase($locale) })} disabled={busy} onclick={() => editInvitation(invitation)}>{$_("common.edit")}</Button>
                  <Button variant="outline" aria-label={$_("admin.deleteNamed", { name: label.toLocaleLowerCase($locale) })} disabled={busy} onclick={() => { deletingInvitation = invitation.id; }}>{$_("common.delete")}</Button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {:else if invitations}
        <p class="field-hint">{$_("admin.noInvitations")}</p>
      {:else if !busy}
        <Button variant="outline" class="fit-action" onclick={loadInvitations}>{$_("admin.loadInvitations")}</Button>
      {/if}
      </section>
      {#if invitationAnalytics}
        <section class="admin-panel" aria-label={$_("admin.analytics")}>
          {@render panelHeading($_("admin.analytics"), $_("admin.analyticsHint"))}
          <dl class="stat-tiles">
            <div><dt>{$_("admin.invitationsCreated")}</dt><dd>{totalInvitations}</dd></div>
            <div><dt>{$_("admin.joinedByInvitation")}</dt><dd>{totalInvitedJoins}</dd></div>
            <div><dt>{$_("admin.inviters")}</dt><dd>{invitationAnalytics.inviters.length}</dd></div>
          </dl>
          <div class="analytics-columns">
            <section aria-label={$_("admin.topInviters")}>
              <h4>{$_("admin.topInviters")}</h4>
              {#if invitationAnalytics.inviters.length}
                <ul class="analytics-list">
                  {#each invitationAnalytics.inviters as inviter (inviter.accountId)}
                    <li>
                      <div>
                        <strong>{inviter.displayName}</strong>
                        <span class="field-hint">{$_("admin.invitationCount", { count: inviter.invitations })}</span>
                      </div>
                      <span class="analytics-count">{$_("admin.joined", { count: inviter.uses })}</span>
                    </li>
                  {/each}
                </ul>
              {:else}
                {@render analyticsEmpty($_("admin.noInviters"), $_("admin.noInvitersHint"))}
              {/if}
            </section>
            <section aria-label={$_("admin.recentJoins")}>
              <h4>{$_("admin.recentJoins")}</h4>
              {#if invitationAnalytics.redemptions.length}
                <ul class="analytics-list">
                  {#each invitationAnalytics.redemptions as joined (joined.accountId)}
                    {@const when = new Date(joined.redeemedAt)}
                    <li>
                      <span class="join-avatar" aria-hidden="true">{Array.from(joined.displayName)[0]?.toUpperCase()}</span>
                      <div>
                        <strong>{joined.displayName}</strong>
                        <Tooltip text={$_("admin.invitation", { id: joined.invitationId.slice(0, 8) })}>{#snippet child({ props })}<span {...props} class="field-hint">{$_("admin.via", { name: joined.invitedByName })}</span>{/snippet}</Tooltip>
                      </div>
                      <Tooltip text={when.toLocaleString($locale, $timeOptions)}>{#snippet child({ props })}<time {...props} class="field-hint" datetime={when.toISOString()}>{when.toLocaleDateString($locale)}</time>{/snippet}</Tooltip>
                    </li>
                  {/each}
                </ul>
              {:else}
                {@render analyticsEmpty($_("admin.noJoins"), $_("admin.noJoinsHint"))}
              {/if}
            </section>
          </div>
        </section>
      {/if}
    {/if}
  </div>
</div>

<style>
  .admin-toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .admin-toolbar > :global(*) { flex: 1 1 11rem; }
  .admin-toolbar > :global(button) { flex: none; }
  .search-field { position: relative; display: flex; align-items: center; flex: 2 1 16rem; }
  .search-field > :global(svg) { position: absolute; inset-inline-start: .6rem; color: var(--muted-foreground); pointer-events: none; }
  .search-field > :global(input) { padding-inline-start: 2rem; }
  .role-title { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; min-width: 0; }
  .role-summary { display: grid; gap: 2px; }
  .users-panel { container-type: inline-size; grid-template-columns: minmax(0, 1fr); }
  .users-heading { display: flex; align-items: center; gap: .5rem; }
  .user-filters { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .5rem; }
  .user-filters .search-field { grid-column: 1 / -1; }
  .users-panel .user-empty { margin: 0; padding-block: .75rem; }
  .user-list { overflow: visible; }
  .user-list li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-areas: "identity actions" "roles roles";
    align-items: start;
    gap: .5rem .75rem;
    padding-block: .75rem;
  }
  .user-identity { grid-area: identity; display: flex; align-items: flex-start; gap: .625rem; }
  .user-details { display: grid; min-width: 0; gap: .125rem; overflow-wrap: anywhere; }
  .user-details .member-badge, .user-roles .role-chip { white-space: normal; overflow-wrap: anywhere; }
  .account-id { font-size: var(--type-caption); }
  .user-roles { grid-area: roles; gap: .375rem; }
  .user-roles .role-chip { min-height: 1.625rem; padding-inline: .5rem; gap: .25rem; overflow: visible; }
  .user-roles .role-chip:has(.role-chip-remove) { padding-inline-end: .125rem; }
  .user-roles .role-chip-remove { flex: none; align-items: center; justify-content: center; width: 1.5rem; height: 1.5rem; }
  .user-actions { grid-area: actions; }
  .add-role { width: min(100%, 8.5rem); }
  .user-panel {
    grid-column: 1 / -1;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: .5rem;
    padding: .65rem .75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--background);
    overflow-wrap: anywhere;
  }
  .user-panel label { display: grid; gap: .25rem; }
  .user-pagination { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: .5rem; }
  .users-panel :global([data-slot="button"]) { height: auto; min-height: var(--control-height); white-space: normal; }
  @container (min-width: 32rem) {
    .user-filters { grid-template-columns: minmax(0, 2fr) repeat(2, minmax(0, 1fr)); }
    .user-filters .search-field { grid-column: auto; }
  }
  @container (min-width: 42rem) {
    .user-list li {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 2.75rem;
      grid-template-areas: "identity roles actions";
      align-items: center;
      column-gap: 1rem;
    }
  }
  @media (pointer: coarse) {
    .users-panel { --control-height: 44px; }
    .user-roles .role-chip-remove { width: 2rem; height: 2rem; }
  }
  .banned-tag { border-color: color-mix(in srgb, var(--destructive) 40%, var(--border)); background: color-mix(in srgb, var(--destructive) 12%, transparent); color: var(--destructive); }
  .permission-groups { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); gap: .75rem; }
  .permission-group { display: flex; flex-direction: column; gap: .55rem; padding: .65rem .75rem; border: 1px solid var(--border); border-radius: var(--radius-md); }
  .permission-group legend { padding-inline: .25rem; font-weight: 600; }
  .admin-form { display: grid; gap: var(--ui-gap); }
  .admin-panel { display: grid; gap: 1rem; padding: var(--ui-gap); border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--card); }
  .admin-panel > label, .motd-field { display: grid; gap: .25rem; }
  .motd-limit { color: var(--destructive); }
  .admin-panel > .field-hint { margin-block-start: -.6rem; }
  .panel-heading { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: .75rem 1rem; }
  .panel-heading h3 { margin: .2rem 0; }
  .panel-heading-actions { display: flex; align-items: center; gap: 8px; }
  .panel-count { min-width: 2rem; height: 2rem; padding-inline: .4rem; display: grid; place-items: center; border-radius: var(--radius-md); background: var(--muted); color: var(--muted-foreground); }
  .admin-panel .admin-members { max-height: none; }
  .admin-panel .admin-members li:last-child { border-bottom: 0; }
  .stat-tiles { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 9rem), 1fr)); gap: .5rem; margin: 0; }
  .stat-tiles div { padding: .6rem .75rem; border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--muted); }
  .stat-tiles dt { color: var(--muted-foreground); font-size: .8rem; }
  .stat-tiles dd { margin: .15rem 0 0; font-size: 1.35rem; font-weight: 600; font-variant-numeric: tabular-nums; }
  .analytics-columns { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 18rem), 1fr)); gap: 1rem 1.5rem; align-items: start; }
  .analytics-columns > section { display: grid; gap: .4rem; min-width: 0; }
  .analytics-columns h4 { margin: 0; font-size: .8rem; font-weight: 600; color: var(--muted-foreground); }
  .analytics-columns p { margin: 0; }
  .analytics-list { display: grid; max-height: 18rem; overflow: auto; margin: 0; padding: 0; list-style: none; }
  .analytics-list li { display: flex; align-items: center; justify-content: space-between; gap: .75rem; padding: .5rem 0; border-bottom: 1px solid var(--border); }
  .analytics-list li:last-child { border-bottom: 0; }
  .analytics-list li > div { display: grid; flex: 1; min-width: 0; }
  .join-avatar { flex: none; width: 2rem; height: 2rem; display: grid; place-items: center; border-radius: 999px; background: var(--muted); color: var(--muted-foreground); font-weight: 600; font-size: .85rem; }
  .analytics-empty { display: grid; justify-items: center; gap: .25rem; padding: 1rem; border: 1px dashed var(--border); border-radius: var(--radius-md); text-align: center; color: var(--muted-foreground); }
  .analytics-empty strong { color: var(--foreground); font-weight: 600; }
  .analytics-list strong, .analytics-list .field-hint { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .analytics-list time, .analytics-count { flex: none; font-variant-numeric: tabular-nums; }
  .analytics-count { font-weight: 600; }
  .invite-link { padding: var(--ui-gap); border: 1px solid var(--border); border-radius: var(--radius-md); }

</style>
