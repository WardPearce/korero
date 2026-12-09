<script lang="ts" module>
  export type MemberMenuTriggerEvents = {
    onkeydown?: (event: KeyboardEvent) => void;
    onclick?: (event: MouseEvent) => void;
    ondblclick?: () => void;
  };
</script>

<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { Activity, Ban, BellOff, BellRing, Coffee, Hand, HeadphoneOff, LogOut, Megaphone, MegaphoneOff, MessageCircle, MicOff, Shield,
    Tag, Volume2 } from "@lucide/svelte";
  import { tick, type Snippet } from "svelte";
  import { heldRoles as memberRoles, roleIds, roleName } from "#lib/roles";
  import ContextActions from "#lib/components/ContextActions.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import * as ContextMenu from "#lib/components/ui/context-menu/index.js";
  import { Root as Slider } from "#lib/components/ui/slider/index.js";
  import { apiFor, messageFrom, requestError, type Channel, type Member, type MemberRequest } from "#lib/connection/client";
  import { banDurationOptions, banPayload, type BanDuration } from "#lib/ban-duration";
  import { maxMemberVolume } from "#lib/preferences";
  import { outranks } from "#lib/permissions";
  import { getWorkspace } from "#lib/workspace";
  import { _ } from "#lib/i18n";
  import { getPokes, pokeAvailability } from "#lib/pokes/pokes.svelte";
  import { voiceApp } from "#lib/connection/platform";

  /**
   * The right-click menu for a person: their roles, direct messages, pokes, volume and moderation.
   * `member` is their live connection, when they have one. Without it their roles and rank are unknown, so the menu
   * offers only what works by account; the server still checks rank before acting.
   */
  let { accountId, displayName, member, channel, disabled = false, openOnClick = false, onDoubleClick, trigger: personTrigger }: {
    accountId: string;
    displayName: string;
    member?: Member;
    /** The channel `member` is in, for channel-scoped actions such as server mute. */
    channel?: Channel;
    disabled?: boolean;
    openOnClick?: boolean;
    onDoubleClick?: () => void;
    trigger: Snippet<[MemberMenuTriggerEvents]>;
  } = $props();

  const workspace = getWorkspace();
  const voiceAvailable = voiceApp();
  const snapshot = $derived(workspace.view.snapshot);
  const ownAccount = $derived(accountId === snapshot?.account.id);
  const canOpenDirectMessage = $derived(!ownAccount && Boolean(snapshot?.directMessages && workspace.serverId));
  const pokes = getPokes();
  const pokeState = $derived(pokeAvailability(snapshot, accountId));
  const pokeWait = $derived(pokes.cooldown(workspace.serverOrigin));
  const pokesMuted = $derived(Boolean(workspace.serverId) && pokes.isMuted(workspace.serverId, accountId));
  // An offline person's rank is unknown; offer what their account allows and let the server refuse.
  const canModerate = $derived(!ownAccount && (member ? outranks(snapshot, member.role) : Boolean(snapshot?.lowerRoles?.length)));
  const roles = $derived(canModerate && member ? snapshot?.assignableRoles ?? [] : []);
  // Owners may badge anyone, themselves included; others only people ranked below them.
  const canSetBadge = $derived(Boolean(snapshot?.serverPermissions.includes("manageRoles") &&
    (snapshot.account.roles?.includes(roleIds.Owner) || canModerate)));
  const heldRoles = $derived(member ? memberRoles(member) : []);
  const shownRoles = $derived(heldRoles.map((id) => roleName(snapshot?.roles, id, $_("roles.unknown"))));
  const canMute = $derived(canModerate && member && channel?.canMute);
  const canGrantTalk = $derived(canModerate && member && channel?.canGrantTalk === true);
  /** Grant lengths offered in the menu; null lasts until they leave the channel. */
  const talkDurations = [null, 300, 900, 3600] as const;
  const canKick = $derived(canModerate && member && snapshot?.serverPermissions.includes("kick"));
  const canBan = $derived(canModerate && snapshot?.serverPermissions.includes("ban"));
  const canAdjustVolume = $derived(voiceAvailable && !ownAccount && snapshot?.lowerRoles !== undefined);
  let dialog = $state<"kick" | "ban">("kick");
  let dialogOpen = $state(false);
  let banDuration = $state<BanDuration>("never");
  let nameDialogOpen = $state(false);
  let nameDraft = $state("");
  let nameError = $state("");
  let savingName = $state(false);
  let badgeDialogOpen = $state(false);
  let badgeDraft = $state("");
  let badgeError = $state("");
  let savingBadge = $state(false);
  const volumeLabelId = $props.id();
  let volumePreview = $state<number>();
  let volume = $derived(volumePreview ?? workspace.memberVolume(accountId));
  let volumeRevision = 0;
  let volumeSlider = $state<HTMLElement | null>(null);

  function openDirectMessage() {
    workspace.showDirectMessage({ accountId, displayName });
  }

  function talkDurationLabel(seconds: typeof talkDurations[number]) {
    if (seconds === null) return $_("member.grantTalkUntilLeave");
    return seconds === 3600 ? $_("member.grantTalkHour") : $_("member.grantTalkMinutes", { minutes: seconds / 60 });
  }

  function act(request: MemberRequest) {
    void workspace.memberAction(request);
  }

  async function saveName(event: SubmitEvent) {
    event.preventDefault();
    if (savingName || !snapshot) return;
    savingName = true;
    nameError = "";
    try {
      const response = await apiFor(workspace.serverOrigin).account.patch({ displayName: nameDraft.trim() });
      if (response.error) throw requestError(response.error);
      nameDialogOpen = false;
    } catch (error) {
      nameError = messageFrom(error);
    } finally {
      savingName = false;
    }
  }

  function editBadge() {
    badgeDraft = member?.badge ?? "";
    badgeError = "";
    badgeDialogOpen = true;
  }

  async function saveBadge(event: SubmitEvent) {
    event.preventDefault();
    if (savingBadge) return;
    savingBadge = true;
    badgeError = "";
    try {
      const response = await apiFor(workspace.serverOrigin).admin.badges.patch({ accountId, badge: badgeDraft.trim() || null });
      if (response.error) throw requestError(response.error);
      badgeDialogOpen = false;
    } catch (error) {
      badgeError = messageFrom(error);
    } finally {
      savingBadge = false;
    }
  }

  function previewVolume(level: number | undefined) {
    volumePreview = level;
    volumeRevision++;
    if (level !== undefined) workspace.previewMemberVolume(accountId, level);
  }

  async function commitVolume(level: number) {
    const revision = volumeRevision;
    await workspace.setMemberVolume(accountId, level);
    if (revision === volumeRevision) volumePreview = undefined;
  }

  async function showDialog(kind: typeof dialog) {
    workspace.actionError = "";
    dialog = kind;
    banDuration = "never";
    await tick();
    dialogOpen = true;
  }

  async function confirm(event: SubmitEvent) {
    event.preventDefault();
    const ok = await workspace.memberAction(dialog === "kick"
      ? { kind: "moderation.kick", payload: { accountId } }
      : { kind: "moderation.ban", payload: banPayload(accountId, banDuration) });
    if (ok) dialogOpen = false;
  }
</script>

<ContextActions {disabled} {openOnClick} onDoubleClick={onDoubleClick}
  onOpenChange={(open) => { if (open) previewVolume(undefined); }}>
  {#snippet content()}
    {#if shownRoles.length}
      <ContextMenu.Group>
        <ContextMenu.GroupHeading>{$_("member.roles")}</ContextMenu.GroupHeading>
        <ul class="flex max-w-64 flex-wrap gap-1 px-1.5 pb-1.5">
          {#each shownRoles as name, index (index)}
            <Tooltip text={name}>{#snippet child({ props })}<li {...props} class="member-badge member-role max-w-full">{name}</li>{/snippet}</Tooltip>
          {/each}
        </ul>
      </ContextMenu.Group>
      <ContextMenu.Separator />
    {/if}
    {#if canOpenDirectMessage}
      <ContextMenu.Item onSelect={openDirectMessage}><MessageCircle /> {$_("member.directMessage")}</ContextMenu.Item>
    {/if}
    {#if pokeState === "available"}
      <ContextMenu.Item disabled={pokeWait > 0} onSelect={() => workspace.poke({ accountId, displayName })}>
        <BellRing /> {pokeWait ? $_("member.pokeWait", { seconds: pokeWait }) : $_("member.poke")}
      </ContextMenu.Item>
      <ContextMenu.Item disabled={pokeWait > 0} onSelect={() => workspace.showPoke({ accountId, displayName })}><BellRing /> {$_("member.pokeWithMessage")}</ContextMenu.Item>
    {:else if pokeState === "offline"}
      <ContextMenu.Item disabled><BellRing /> {$_("member.pokeOffline")}</ContextMenu.Item>
    {/if}
    {#if !ownAccount && workspace.serverId && snapshot?.pokeMaxLength}
      <ContextMenu.Item onSelect={() => pokesMuted
        ? pokes.unmute(workspace.serverId, accountId)
        : pokes.mute(workspace.serverId, accountId, displayName)}>
        <BellOff /> {pokesMuted ? $_("member.unmutePokes") : $_("member.mutePokes")}
      </ContextMenu.Item>
    {/if}
    {#if ownAccount}
      <ContextMenu.Item onSelect={() => { nameDraft = displayName; nameError = ""; nameDialogOpen = true; }}>{$_("member.changeName")}</ContextMenu.Item>
    {/if}
    {#if canAdjustVolume}
      <ContextMenu.Item closeOnSelect={false} aria-labelledby={volumeLabelId} class="min-w-44 flex-col items-stretch gap-0"
        onSelect={() => volumeSlider?.querySelector<HTMLElement>('[role="slider"]')?.focus()}>
        <div class="flex items-center gap-1.5">
          <Volume2 aria-hidden="true" />
          <span id={volumeLabelId}>{$_("member.volume")}</span>
          <span class="ml-auto tabular-nums">{volume}%</span>
        </div>
        <Slider type="single" min={0} max={maxMemberVolume} class="min-h-6" thumbLabelledBy={volumeLabelId}
          bind:ref={volumeSlider} value={volume} onValueChange={previewVolume} onValueCommit={commitVolume} />
      </ContextMenu.Item>
    {/if}
    {#if member}
      {@const connectionId = member.connectionId}
      <ContextMenu.Item onSelect={() => workspace.showConnectionInfo(connectionId)}><Activity /> {$_("member.connectionInfo")}</ContextMenu.Item>
    {/if}
    {#if canSetBadge}
      <ContextMenu.Separator />
      <ContextMenu.Item onSelect={editBadge}><Tag /> {member?.badge ? $_("member.editBadge") : $_("member.setBadge")}</ContextMenu.Item>
    {/if}
    {#if roles.length}
      {#if !canSetBadge}<ContextMenu.Separator />{/if}
      <ContextMenu.Sub>
        <ContextMenu.SubTrigger><Shield /> {$_("member.roles")}</ContextMenu.SubTrigger>
        <ContextMenu.SubContent class="max-h-(--bits-context-menu-content-available-height) overflow-y-auto">
          {#each roles as role (role)}
            {@const held = heldRoles.includes(role)}
            <ContextMenu.CheckboxItem checked={held}
              onCheckedChange={(checked) => act({ kind: checked ? "role.add" : "role.remove", payload: { accountId, role } })}>
              {roleName(snapshot?.roles, role, $_("roles.unknown"))}
            </ContextMenu.CheckboxItem>
          {/each}
        </ContextMenu.SubContent>
      </ContextMenu.Sub>
    {/if}
    {#if canMute || canGrantTalk || canKick || canBan}
      <ContextMenu.Separator />
      <ContextMenu.Group>
        <ContextMenu.GroupHeading>{$_("member.moderation")}</ContextMenu.GroupHeading>
        {#if canMute && member}
          {@const { connectionId, adminMuted, adminDeafened } = member}
          <ContextMenu.Item onSelect={() => act({ kind: "moderation.mute", payload: { connectionId, muted: !adminMuted } })}>
            <MicOff /> {adminMuted ? $_("member.serverUnmute") : $_("member.serverMute")}
          </ContextMenu.Item>
          <ContextMenu.Item onSelect={() => act({ kind: "moderation.deafen", payload: { connectionId, deafened: !adminDeafened } })}>
            <HeadphoneOff /> {adminDeafened ? $_("member.serverUndeafen") : $_("member.serverDeafen")}
          </ContextMenu.Item>
          {#if member.afk === false}
            <ContextMenu.Item onSelect={() => act({ kind: "moderation.afk", payload: { connectionId } })}>
              <Coffee /> {$_("member.markAfk")}
            </ContextMenu.Item>
          {/if}
        {/if}
        {#if canGrantTalk && member}
          {@const { connectionId, talkGranted, talkRequest, canTalk } = member}
          {#if talkGranted}
            <ContextMenu.Item onSelect={() => act({ kind: "talk.revoke", payload: { connectionId } })}>
              <MegaphoneOff /> {$_("member.revokeTalk")}
            </ContextMenu.Item>
          {:else if canTalk === false}
            <ContextMenu.Sub>
              <ContextMenu.SubTrigger><Megaphone /> {$_("member.grantTalk")}</ContextMenu.SubTrigger>
              <ContextMenu.SubContent>
                {#each talkDurations as expiresInSeconds (expiresInSeconds)}
                  <ContextMenu.Item onSelect={() => act({ kind: "talk.grant", payload: { connectionId, expiresInSeconds } })}>
                    {talkDurationLabel(expiresInSeconds)}
                  </ContextMenu.Item>
                {/each}
              </ContextMenu.SubContent>
            </ContextMenu.Sub>
          {/if}
          {#if talkRequest}
            <ContextMenu.Item onSelect={() => act({ kind: "talk.dismissRequest", payload: { connectionId } })}>
              <Hand /> {$_("member.dismissTalkRequest")}
            </ContextMenu.Item>
          {/if}
        {/if}
        {#if canKick}
          <ContextMenu.Item onSelect={() => showDialog("kick")}><LogOut /> {$_("member.kickFromServer")}</ContextMenu.Item>
        {/if}
        {#if canBan}
          <ContextMenu.Item variant="destructive" onSelect={() => showDialog("ban")}><Ban /> {$_("member.banFromServer")}</ContextMenu.Item>
        {/if}
      </ContextMenu.Group>
    {/if}
  {/snippet}
  {#snippet trigger(props)}{@render personTrigger(props)}{/snippet}
</ContextActions>

{#if nameDialogOpen}
  <Modal bind:open={nameDialogOpen} title={$_("member.nameTitle")} description={$_("member.nameDescription")}>
    <form class="dialog-form" onsubmit={saveName}>
      <label>{$_("member.displayName")}<Input required maxlength={80} bind:value={nameDraft} /></label>
      {#if nameError}<p class="form-error" role="alert">{nameError}</p>{/if}
      <div class="dialog-actions">
        <Button variant="outline" type="button" onclick={() => { nameDialogOpen = false; }}>{$_("common.cancel")}</Button>
        <Button type="submit" disabled={savingName}>{savingName ? $_("common.saving") : $_("member.saveName")}</Button>
      </div>
    </form>
  </Modal>
{/if}

{#if badgeDialogOpen}
  <Modal bind:open={badgeDialogOpen} title={$_("member.badgeTitle", { name: displayName })} description={$_("member.badgeDescription")}>
    <form class="dialog-form" onsubmit={saveBadge}>
      <label>{$_("member.badge")}<Input maxlength={32} bind:value={badgeDraft} /></label>
      {#if badgeError}<p class="form-error" role="alert">{badgeError}</p>{/if}
      <div class="dialog-actions">
        <Button variant="outline" type="button" onclick={() => { badgeDialogOpen = false; }}>{$_("common.cancel")}</Button>
        <Button type="submit" disabled={savingBadge || Boolean(member && (badgeDraft.trim() || null) === (member.badge ?? null))}>
          {savingBadge ? $_("common.saving") : $_("member.saveBadge")}
        </Button>
      </div>
    </form>
  </Modal>
{/if}

{#if dialogOpen}
  <Modal bind:open={dialogOpen}
    title={$_(dialog === "kick" ? "member.kickTitle" : "member.banTitle", { name: displayName })}
    description={dialog === "kick" ? $_("member.kickDescription") : $_("member.banDescription")}>
    <form class="dialog-form" onsubmit={confirm}>
      {#if dialog === "ban"}
        <SelectField label={$_("member.expiresAfter")} options={banDurationOptions.map((option) => ({ ...option, label: $_(option.label) }))}
          bind:value={banDuration} />
      {/if}
      {#if workspace.actionError}<p class="form-error" role="alert">{workspace.actionError}</p>{/if}
      <div class="dialog-actions">
        <Button variant="outline" type="button" onclick={() => { dialogOpen = false; }}>{$_("common.cancel")}</Button>
        <Button type="submit" variant="default" disabled={Boolean(workspace.pending)}>
          {dialog === "kick" ? $_("member.kick") : $_("member.ban")}
        </Button>
      </div>
    </form>
  </Modal>
{/if}
