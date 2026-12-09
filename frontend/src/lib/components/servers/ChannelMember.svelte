<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { Gamepad2, Hand, Megaphone, MonitorUp, HeadphoneOff, MicOff } from "@lucide/svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import MemberMenu from "#lib/components/servers/MemberMenu.svelte";
  import { displayedRole as displayedRoleId, roleName } from "#lib/roles";
  import type { Channel, Member } from "#lib/connection/client";
  import { getWorkspace } from "#lib/workspace";
  import { memberSpeaking } from "#lib/media/own-voice.svelte";
  import { _ } from "#lib/i18n";
  import { messageTime } from "#lib/time-format";

  let { channel, member, selected, playing = false, onToggleSelection, onDragStart, onDragEnd }: {
    channel: Channel;
    member: Member;
    selected: boolean;
    /** Seated in an activity in this channel. */
    playing?: boolean;
    onToggleSelection?: () => void;
    onDragStart?: (event: DragEvent) => void;
    onDragEnd: () => void;
  } = $props();
  const workspace = getWorkspace();
  const snapshot = $derived(workspace.view.snapshot);
  const ownAccount = $derived(member.accountId === snapshot?.account.id);
  const canOpenDirectMessage = $derived(!ownAccount && Boolean(snapshot?.directMessages && workspace.serverId));
  const displayedRole = $derived.by(() => {
    const id = displayedRoleId(snapshot?.roles, member);
    return id && roleName(snapshot?.roles, id, $_("roles.unknown"));
  });
  const speaking = $derived(memberSpeaking(member, channel.id, workspace.view));
  const sharingScreen = $derived(snapshot?.channelId === channel.id &&
    snapshot.screens?.some(({ connectionId }) => connectionId === member.connectionId));

  const talkRequestLabel = $derived(member.talkRequest?.message
    ? $_("member.talkRequestedMessage", { message: member.talkRequest.message }) : $_("member.talkRequested"));
  const talkGrantLabel = $derived(member.talkGranted?.expiresAt
    ? $_("member.talkGrantedUntil", { time: $messageTime.format(member.talkGranted.expiresAt) }) : $_("member.talkGranted"));
  // Lacking talk power is treated like a mute for the toolbar, but shown distinctly in the member list.
  const cannotTalk = $derived(member.canTalk === false && !member.adminMuted);

  const enabled = $derived(workspace.view.phase === "online" && !workspace.pending);
</script>

<li>
  <MemberMenu accountId={member.accountId} displayName={member.displayName} {member} {channel} disabled={!enabled} openOnClick
    onDoubleClick={canOpenDirectMessage ? () => workspace.showDirectMessage(member) : undefined}>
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
              <Tooltip text={member.displayName}>{#snippet child({ props })}<span {...props} class="truncate">{member.displayName}</span>{/snippet}</Tooltip>
              {#if playing}
                <Tooltip text={$_("activities.tree.inActivity")}>{#snippet child({ props })}
                  <span {...props} class="shrink-0 text-(--primary)">
                    <Gamepad2 size={14} aria-hidden="true" />
                    <span class="sr-only">{$_("activities.tree.inActivity")}</span>
                  </span>
                {/snippet}</Tooltip>
              {/if}
              {#if sharingScreen}
                <Tooltip text={$_("member.sharingScreen")}>{#snippet child({ props })}
                  <span {...props} class="shrink-0 text-(--destructive)">
                    <MonitorUp size={16} aria-hidden="true" />
                    <span class="sr-only">{$_("member.sharingScreen")}</span>
                  </span>
                {/snippet}</Tooltip>
              {/if}
            </span>
            {#if displayedRole}<Tooltip text={displayedRole}>{#snippet child({ props })}<span {...props} class="member-badge member-role">{displayedRole}</span>{/snippet}</Tooltip>{/if}
            {#if member.badge}<Tooltip text={member.badge}>{#snippet child({ props })}<span {...props} class="member-badge">{member.badge}</span>{/snippet}</Tooltip>{/if}
          </span>
          {#if member.afk}
            <span class="member-afk">
              <span class="afk-label">{$_("voice.afk")}</span>
              {#if member.afkMessage}<Tooltip text={member.afkMessage}>{#snippet child({ props })}<span {...props} class="afk-message">{member.afkMessage}</span>{/snippet}</Tooltip>{/if}
            </span>
          {/if}
        </span>
        {#if member.adminDeafened || member.deafened || member.adminMuted || member.muted || cannotTalk || member.talkRequest || member.talkGranted}
          <span class="member-states">
            {#if member.talkRequest}
              <Tooltip text={talkRequestLabel}>{#snippet child({ props })}
                <span {...props} class="inline-flex">
                  <Hand size={16} strokeWidth={2.25} class="member-state member-state-request" role="img" aria-label={talkRequestLabel} />
                </span>
              {/snippet}</Tooltip>
            {/if}
            {#if member.talkGranted}
              <Tooltip text={talkGrantLabel}>{#snippet child({ props })}
                <span {...props} class="inline-flex">
                  <Megaphone size={16} strokeWidth={2.25} class="member-state member-state-granted" role="img" aria-label={talkGrantLabel} />
                </span>
              {/snippet}</Tooltip>
            {/if}
            {#if cannotTalk && !member.muted}
              <Tooltip text={$_("member.cannotTalk")}>{#snippet child({ props })}
                <span {...props} class="inline-flex">
                  <MicOff size={16} strokeWidth={2.25} class="member-state member-state-talk" role="img" aria-label={$_("member.cannotTalk")} />
                </span>
              {/snippet}</Tooltip>
            {/if}
            {#if member.adminDeafened || member.deafened}
              <Tooltip text={member.adminDeafened ? $_("member.serverDeafened") : $_("common.deafened")}>{#snippet child({ props })}
                <span {...props} class="inline-flex">
                  <HeadphoneOff size={16} strokeWidth={2.25} class={member.adminDeafened ? "member-state member-state-server" : "member-state"}
                    role="img" aria-label={member.adminDeafened ? $_("member.serverDeafened") : $_("common.deafened")} />
                </span>
              {/snippet}</Tooltip>
            {/if}
            {#if member.adminMuted || member.muted}
              <Tooltip text={member.adminMuted ? $_("member.serverMuted") : $_("common.muted")}>{#snippet child({ props })}
                <span {...props} class="inline-flex">
                  <MicOff size={16} strokeWidth={2.25} class={member.adminMuted ? "member-state member-state-server" : cannotTalk ? "member-state member-state-talk" : "member-state"}
                    role="img" aria-label={member.adminMuted ? $_("member.serverMuted") : $_("common.muted")} />
                </span>
              {/snippet}</Tooltip>
            {/if}
          </span>
        {/if}
      </button>
    {/snippet}
  </MemberMenu>
</li>
