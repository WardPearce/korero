<script lang="ts" module>
  import type { MentionKind } from "#lib/chat/mentions";

  /** What the card shows for a mention pill; `roles` is undefined when the account's roles are not known here. */
  export type MentionCardData =
    | { kind: "account"; accountId: string; name: string; roles?: string[]; badge?: string | null; online: boolean; me: boolean }
    | { kind: "role"; name: string; me: boolean };
</script>

<script lang="ts">
  import { Popover as PopoverPrimitive } from "bits-ui";
  import { onDestroy } from "svelte";
  import { AtSign } from "@lucide/svelte";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import Avatar from "#lib/components/Avatar.svelte";
  import { parseMention } from "#lib/chat/mentions";
  import { _ } from "#lib/i18n";

  // One shared card for mention pills in rendered messages, which are built outside Svelte, and for anything
  // else marked with `data-mention-card="kind:target"`, such as a message author's name.
  let { resolve, openDelay = 350, closeDelay = 150 }: {
    resolve: (kind: MentionKind, target: string) => MentionCardData | undefined;
    openDelay?: number;
    closeDelay?: number;
  } = $props();

  let anchor = $state<HTMLElement | null>(null);
  let card = $state<MentionCardData>();
  let open = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function pillOf(event: Event) {
    return event.target instanceof Element ? event.target.closest<HTMLElement>("[data-mention-card], .chat-mention[data-mention]") : null;
  }

  function show(pill: HTMLElement, immediate: boolean) {
    clearTimeout(timer);
    const parsed = parseMention(pill.dataset.mentionCard ?? pill.dataset.mention);
    const data = parsed && resolve(parsed.kind, parsed.target);
    if (!data) return hide(true);
    const reveal = () => { anchor = pill; card = data; open = true; };
    if (immediate || open) reveal();
    else timer = setTimeout(reveal, openDelay);
  }

  function hide(immediate = false) {
    clearTimeout(timer);
    if (immediate) open = false;
    else timer = setTimeout(() => { open = false; }, closeDelay);
  }

  function pointerOver(event: PointerEvent) {
    if (event.pointerType === "touch") return;
    const pill = pillOf(event);
    if (pill && (pill !== anchor || !open)) show(pill, false);
    else if (pill) clearTimeout(timer);
  }

  function pointerOut(event: PointerEvent) {
    const pill = pillOf(event);
    if (!pill) return;
    const next = event.relatedTarget instanceof Node ? event.relatedTarget : null;
    if (!next || !pill.contains(next)) hide();
  }

  function focusIn(event: FocusEvent) {
    const pill = pillOf(event);
    if (pill?.matches(":focus-visible")) show(pill, true);
  }

  function focusOut(event: FocusEvent) {
    if (pillOf(event)) hide(true);
  }

  onDestroy(() => clearTimeout(timer));
</script>

<svelte:document onpointerover={pointerOver} onpointerout={pointerOut} onfocusin={focusIn} onfocusout={focusOut}
  onscrollcapture={() => { if (open) hide(true); }} />
<svelte:window onblur={() => hide(true)} />

<PopoverPrimitive.Root bind:open={() => open && Boolean(anchor?.isConnected), (value) => { if (!value) hide(true); }}>
  {#if anchor && card}
    <Popover.Content customAnchor={anchor} side="top" align="start" class="mention-card w-64" trapFocus={false}
      portalProps={{ to: anchor.closest("dialog") ?? "body" }}
      onOpenAutoFocus={(event) => event.preventDefault()} onCloseAutoFocus={(event) => event.preventDefault()}
      onpointerenter={() => clearTimeout(timer)} onpointerleave={() => hide()}>
      {#if card.kind === "account"}
        <div class="mention-card-header">
          <Avatar name={card.name} accountId={card.accountId} />
          <div class="min-w-0">
            <p class="mention-card-name truncate">{card.name}</p>
            <p class="mention-card-status">
              <span class={["mention-card-dot", { online: card.online }]} aria-hidden="true"></span>
              {card.me ? $_("chat.mentionCard.you") : card.online ? $_("chat.mentionCard.online") : $_("chat.mentionCard.offline")}
            </p>
          </div>
        </div>
        {#if card.badge}<p class="mention-card-badge truncate">{card.badge}</p>{/if}
        {#if card.roles?.length}
          <div>
            <p class="mention-card-heading">{$_("member.roles")}</p>
            <ul class="mention-card-roles">
              {#each card.roles as role, index (index)}<li>{role}</li>{/each}
            </ul>
          </div>
        {/if}
      {:else}
        <div class="mention-card-header">
          <span class="mention-card-role-icon" aria-hidden="true"><AtSign size={18} /></span>
          <div class="min-w-0">
            <p class="mention-card-name truncate">{card.name}</p>
            <p class="mention-card-status">{card.me ? $_("chat.mentionCard.yourRole") : $_("channelPermissions.role")}</p>
          </div>
        </div>
      {/if}
    </Popover.Content>
  {/if}
</PopoverPrimitive.Root>

<style>
  .mention-card-header { display: flex; align-items: center; gap: 10px; }
  .mention-card-name { font-weight: 600; }
  .mention-card-status { display: flex; align-items: center; gap: 6px; color: var(--muted-foreground); font-size: var(--type-small); }
  .mention-card-dot { width: 8px; height: 8px; border-radius: 999px; background: var(--muted-foreground); }
  .mention-card-dot.online { background: var(--success); }
  .mention-card-badge { color: var(--muted-foreground); font-size: var(--type-small); }
  .mention-card-heading { margin-block-end: 4px; color: var(--muted-foreground); font-size: var(--type-small); font-weight: 600; text-transform: uppercase; letter-spacing: .04em; }
  .mention-card-roles { display: flex; flex-wrap: wrap; gap: 4px; }
  .mention-card-roles li { padding: 1px 8px; border: 1px solid var(--border); border-radius: 999px; font-size: var(--type-small); }
  .mention-card-role-icon { display: grid; place-items: center; width: 32px; height: 32px; border-radius: 999px;
    background: color-mix(in srgb, var(--primary) 18%, transparent); color: var(--primary); }
</style>
