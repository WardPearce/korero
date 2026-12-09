<script lang="ts">
  import { Hand, Megaphone, X } from "@lucide/svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { Member, MemberRequest } from "#lib/connection/client";
  import { _ } from "#lib/i18n";

  /**
   * Pending requests to talk in the voice channel, for someone who can answer them. A request leaves the list
   * once it is granted, dismissed, withdrawn or its member leaves; hiding one here only hides it on this device.
   */
  let { requests, disabled = false, onact }: {
    requests: Member[];
    disabled?: boolean;
    onact: (request: MemberRequest) => void;
  } = $props();

  let hidden = $state<string[]>([]);
  const key = (member: Member) => `${member.connectionId}/${member.talkRequest?.requestedAt}`;
  const shown = $derived(requests.filter((member) => !hidden.includes(key(member))));
</script>

{#if shown.length}
  <ol class="talk-requests fixed right-3 bottom-[max(0.75rem,var(--safe-area-inset-bottom))] z-50 grid w-[min(22rem,calc(100vw-1.5rem))] gap-2"
    aria-label={$_("member.talkRequests")}>
    {#each shown as member (key(member))}
      {@const connectionId = member.connectionId}
      <li class="talk-request flex items-start gap-3 rounded-lg border bg-popover p-3 text-popover-foreground shadow-lg">
        <Hand size={20} class="mt-0.5 shrink-0 text-(--primary)" aria-hidden="true" />
        <div class="min-w-0 flex-1 wrap-anywhere">
          <p class="text-sm"><strong>{member.displayName}</strong> · {$_("member.talkRequested")}</p>
          {#if member.talkRequest?.message}<p class="mt-0.5 text-sm">{member.talkRequest.message}</p>{/if}
          <div class="mt-2 flex flex-wrap gap-1.5">
            <Button size="sm" {disabled} onclick={() => onact({ kind: "talk.grant", payload: { connectionId, expiresInSeconds: null } })}>
              <Megaphone aria-hidden="true" /> {$_("member.grantTalk")}
            </Button>
            <Button size="sm" variant="outline" {disabled} onclick={() => onact({ kind: "talk.dismissRequest", payload: { connectionId } })}>
              {$_("member.dismissTalkRequest")}
            </Button>
          </div>
        </div>
        <IconButton label={$_("member.hideTalkRequest")} onclick={() => { hidden = [...hidden, key(member)]; }}>
          <X size={16} aria-hidden="true" />
        </IconButton>
      </li>
    {/each}
  </ol>
{/if}

<style>
  /* Cards overlap the desktop title bar region on small windows, whose drag region would otherwise swallow clicks. */
  .talk-request { -webkit-app-region: no-drag; animation: talk-request-in 160ms ease-out; }
  @keyframes talk-request-in { from { opacity: 0; transform: translateY(6px); } }
  @media (prefers-reduced-motion: reduce) {
    .talk-request { animation: none; }
  }
</style>
