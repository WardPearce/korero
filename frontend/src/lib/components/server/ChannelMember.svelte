<script lang="ts">
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { Activity, Ban, BellOff, BellRing, HeadphoneOff, LogOut, MessageCircle, MicOff, MonitorUp, Shield, Volume2 } from "@lucide/svelte";
  import { tick } from "svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import { displayedRole as displayedRoleId, roleName } from "#lib/roles";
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

  let { channel, member, selected, onToggleSelection, onDragStart, onDragEnd }: {
    channel: Channel;
    member: Member;
    selected: boolean;
    onToggleSelection?: () => void;
    onDragStart?: (event: DragEvent) => void;
    onDragEnd: () => void;
  } = $props();
  const workspace = getWorkspace();
  import { voiceApp } from "#lib/connection/platform";

  const voiceAvailable = voiceApp();
  const snapshot = $derived(workspace.view.snapshot);
  const ownAccount = $derived(member.accountId === snapshot?.account.id);
  const canOpenDirectMessage = $derived(!ownAccount && Boolean(snapshot?.directMessages && workspace.serverId));
  const pokes = getPokes();
  const pokeState = $derived(pokeAvailability(snapshot, member.accountId));
  const pokeWait = $derived(pokes.cooldown(workspace.serverOrigin));
  const pokesMuted = $derived(Boolean(workspace.serverId) && pokes.isMuted(workspace.serverId, member.accountId));
  const canModerate = $derived(!ownAccount && outranks(snapshot, member.role));
  const displayedRole = $derived.by(() => {
    const id = displayedRoleId(snapshot?.roles, member);
    return id && roleName(snapshot?.roles, id, $_("roles.unknown"));
  });
  const roles = $derived(canModerate ? snapshot?.assignableRoles ?? [] : []);
  const heldRoles = $derived(member.roles ?? (member.role ? [member.role] : []));
  const canMute = $derived(canModerate && channel.canMute);
  const canKick = $derived(canModerate && snapshot?.serverPermissions.includes("kick"));
  const canBan = $derived(canModerate && snapshot?.serverPermissions.includes("ban"));
  const speaking = $derived(!member.afk && (member.speaking ?? workspace.view.speaking.includes(member.connectionId)));
  const sharingScreen = $derived(snapshot?.channelId === channel.id &&
    snapshot.screens?.some(({ connectionId }) => connectionId === member.connectionId));
  const canAdjustVolume = $derived(voiceAvailable && !ownAccount && snapshot?.lowerRoles !== undefined);
  let dialog = $state<"kick" | "ban">("kick");
  let dialogOpen = $state(false);
  let banDuration = $state<BanDuration>("never");
  let nameDialogOpen = $state(false);
  let nameDraft = $state("");
  let nameError = $state("");
  let savingName = $state(false);
  const volumeLabelId = $props.id();
  let volumePreview = $state<number>();
  let volume = $derived(volumePreview ?? workspace.memberVolume(member.accountId));
  let volumeRevision = 0;
  let volumeSlider = $state<HTMLElement | null>(null);

  const enabled = $derived(workspace.view.phase === "online" && !workspace.pending);

  function openDirectMessage() {
    workspace.showDirectMessages(member.accountId);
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

  function previewVolume(level: number | undefined) {
    volumePreview = level;
    volumeRevision++;
  }

  async function commitVolume(level: number) {
    const revision = volumeRevision;
    await workspace.setMemberVolume(member.accountId, level);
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
      ? { kind: "moderation.kick", payload: { accountId: member.accountId } }
      : { kind: "moderation.ban", payload: banPayload(member.accountId, banDuration) });
    if (ok) dialogOpen = false;
  }
</script>

<li>
  <ContextActions disabled={!enabled} openOnClick onDoubleClick={canOpenDirectMessage ? openDirectMessage : undefined}
    onOpenChange={(open) => { if (open) previewVolume(undefined); }}>
    {#snippet content()}
      {#if displayedRole}
        <ContextMenu.Label class="wrap-anywhere">{$_("member.role", { role: displayedRole })}</ContextMenu.Label>
        <ContextMenu.Separator />
      {/if}
      {#if canOpenDirectMessage}
        <ContextMenu.Item onSelect={openDirectMessage}><MessageCircle /> {$_("member.directMessage")}</ContextMenu.Item>
      {/if}
      {#if pokeState === "available"}
        <ContextMenu.Item disabled={pokeWait > 0} onSelect={() => workspace.poke(member)}>
          <BellRing /> {pokeWait ? $_("member.pokeWait", { seconds: pokeWait }) : $_("member.poke")}
        </ContextMenu.Item>
        <ContextMenu.Item disabled={pokeWait > 0} onSelect={() => workspace.showPoke(member)}><BellRing /> {$_("member.pokeWithMessage")}</ContextMenu.Item>
      {:else if pokeState === "offline"}
        <ContextMenu.Item disabled><BellRing /> {$_("member.pokeOffline")}</ContextMenu.Item>
      {/if}
      {#if !ownAccount && workspace.serverId && snapshot?.pokeMaxLength}
        <ContextMenu.Item onSelect={() => pokesMuted
          ? pokes.unmute(workspace.serverId, member.accountId)
          : pokes.mute(workspace.serverId, member.accountId, member.displayName)}>
          <BellOff /> {pokesMuted ? $_("member.unmutePokes") : $_("member.mutePokes")}
        </ContextMenu.Item>
      {/if}
      {#if ownAccount}
        <ContextMenu.Item onSelect={() => { nameDraft = member.displayName; nameError = ""; nameDialogOpen = true; }}>{$_("member.changeName")}</ContextMenu.Item>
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
      <ContextMenu.Item onSelect={() => workspace.showConnectionInfo(member.connectionId)}><Activity /> {$_("member.connectionInfo")}</ContextMenu.Item>
      {#if roles.length}
        <ContextMenu.Separator />
        <ContextMenu.Sub>
          <ContextMenu.SubTrigger><Shield /> {$_("member.roles")}</ContextMenu.SubTrigger>
          <ContextMenu.SubContent class="max-h-(--bits-context-menu-content-available-height) overflow-y-auto">
            {#each roles as role (role)}
              {@const held = heldRoles.includes(role)}
              <ContextMenu.CheckboxItem checked={held}
                onCheckedChange={(checked) => act({ kind: checked ? "role.add" : "role.remove", payload: { accountId: member.accountId, role } })}>
                {roleName(snapshot?.roles, role, $_("roles.unknown"))}
              </ContextMenu.CheckboxItem>
            {/each}
          </ContextMenu.SubContent>
        </ContextMenu.Sub>
      {/if}
      {#if canMute || canKick || canBan}
        <ContextMenu.Separator />
        <ContextMenu.Group>
          <ContextMenu.GroupHeading>{$_("member.moderation")}</ContextMenu.GroupHeading>
          {#if canMute}
            <ContextMenu.Item onSelect={() => act({ kind: "moderation.mute", payload: { connectionId: member.connectionId, muted: !member.adminMuted } })}>
              <MicOff /> {member.adminMuted ? $_("member.serverUnmute") : $_("member.serverMute")}
            </ContextMenu.Item>
            <ContextMenu.Item onSelect={() => act({ kind: "moderation.deafen", payload: { connectionId: member.connectionId, deafened: !member.adminDeafened } })}>
              <HeadphoneOff /> {member.adminDeafened ? $_("member.serverUndeafen") : $_("member.serverDeafen")}
            </ContextMenu.Item>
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
    {#snippet trigger(props)}
      <button {...props} type="button" class="tree-member member-target" tabindex={enabled ? 0 : -1}
        aria-haspopup={enabled ? "menu" : undefined} aria-pressed={onToggleSelection ? selected : undefined}
        draggable={enabled && Boolean(onDragStart)}
        onclick={(event) => {
          if (enabled && onToggleSelection && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            onToggleSelection();
          } else props.onclick?.(event);
        }}
        ondblclick={(event) => {
          if (!onToggleSelection || !(event.ctrlKey || event.metaKey)) props.ondblclick?.();
        }}
        ondragstart={(event) => {
          if (enabled && onDragStart) onDragStart(event);
          else event.preventDefault();
        }}
        ondragend={onDragEnd}>
        <Avatar name={member.displayName} accountId={member.accountId} {speaking} afk={member.afk} />
        <span class="member-details">
          <span class="member-line">
            <span class="inline-flex min-w-0 items-center gap-1.5">
              <span class="truncate" title={member.displayName}>{member.displayName}</span>
              {#if sharingScreen}
                <span class="shrink-0 text-(--destructive)" title={$_("member.sharingScreen")}>
                  <MonitorUp size={16} aria-hidden="true" />
                  <span class="sr-only">{$_("member.sharingScreen")}</span>
                </span>
              {/if}
            </span>
            {#if displayedRole}<span class="member-badge member-role" title={displayedRole}>{displayedRole}</span>{/if}
            {#if member.badge}<span class="member-badge" title={member.badge}>{member.badge}</span>{/if}
          </span>
          {#if member.afk}
            <span class="member-afk">
              <span class="afk-label">{$_("voice.afk")}</span>
              {#if member.afkMessage}<span class="afk-message" title={member.afkMessage}>{member.afkMessage}</span>{/if}
            </span>
          {/if}
        </span>
        {#if member.adminDeafened || member.deafened || member.adminMuted || member.muted}
          <span class="member-states">
            {#if member.adminDeafened || member.deafened}
              <HeadphoneOff size={16} strokeWidth={2.25} class={member.adminDeafened ? "member-state member-state-server" : "member-state"}
                role="img" aria-label={member.adminDeafened ? $_("member.serverDeafened") : $_("common.deafened")}
                title={member.adminDeafened ? $_("member.serverDeafened") : $_("common.deafened")} />
            {/if}
            {#if member.adminMuted || member.muted}
              <MicOff size={16} strokeWidth={2.25} class={member.adminMuted ? "member-state member-state-server" : "member-state"}
                role="img" aria-label={member.adminMuted ? $_("member.serverMuted") : $_("common.muted")}
                title={member.adminMuted ? $_("member.serverMuted") : $_("common.muted")} />
            {/if}
          </span>
        {/if}
      </button>
    {/snippet}
  </ContextActions>
</li>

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

{#if dialogOpen}
  <Modal bind:open={dialogOpen}
    title={$_(dialog === "kick" ? "member.kickTitle" : "member.banTitle", { name: member.displayName })}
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
