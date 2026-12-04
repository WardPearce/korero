<script lang="ts">
  import { Search } from "@lucide/svelte";
  import { onDestroy } from "svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Input } from "#lib/components/ui/input/index.js";
  import { messageFrom } from "#lib/connection/client";
  import { searchArchive, type ArchivedDirectMessage } from "#lib/chat/direct-archive";
  import { contactSession, type ContactRoute, type DirectContact } from "#lib/chat/contact-routes";
  import { matchParts } from "#lib/chat/search-highlight";
  import { _, locale } from "#lib/i18n";
  import { messageTime } from "#lib/time-format";
  import { getWorkspace } from "#lib/workspace";

  /** Searches the direct messages archived on this device across every contact and server. */
  let { open = $bindable() }: { open: boolean } = $props();
  const workspace = getWorkspace();
  let query = $state("");
  let searched = $state("");
  let found = $state.raw<ArchivedDirectMessage[] | null>(null);
  let error = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  let request = 0;
  type Result = { message: ArchivedDirectMessage; contact: DirectContact; route: ContactRoute };
  const results = $derived(found?.flatMap((message): Result[] => {
    for (const contact of workspace.allContacts) {
      const route = contact.routes.find((candidate) => candidate.identity === message.identity && candidate.serverId === message.serverId &&
        candidate.ownerId === message.ownerId && candidate.peerId === message.peerId && (!message.origin || candidate.origin === message.origin));
      if (route) return [{ message, contact, route }];
    }
    return [];
  }) ?? null);

  onDestroy(() => clearTimeout(timer));

  function queue() {
    clearTimeout(timer);
    const id = ++request;
    const text = query.trim();
    const identity = workspace.identity?.publicKey;
    error = "";
    if (!text || !identity) {
      found = null;
      searched = "";
      return;
    }
    timer = setTimeout(async () => {
      try {
        const messages = await searchArchive(identity, text);
        if (id !== request) return;
        found = messages;
        searched = text;
      } catch (cause) {
        if (id === request) error = messageFrom(cause);
      }
    }, 150);
  }

  /** Cuts a long message to the text around the first match. */
  function snippet(text: string, query: string) {
    const at = Math.max(0, text.toLocaleLowerCase().indexOf(query.toLocaleLowerCase()));
    const start = Math.max(0, at - 60);
    return (start ? "…" : "") + text.slice(start, start + 240) + (start + 240 < text.length ? "…" : "");
  }

  function sender({ message, contact, route }: Result) {
    if (message.senderId !== route.ownerId) return contact.name;
    return contactSession(route, workspace.contactSessions)?.snapshot.account.displayName ?? workspace.identity?.username ?? "";
  }

  function show({ message, contact, route }: Result) {
    open = false;
    workspace.showContact(contact, { id: message.id, createdAt: message.createdAt, origin: route.origin });
  }
</script>

<Modal bind:open title={$_("dm.searchLabel")} description={$_("dm.searchHint")}>
  {#snippet icon()}<Search size={20} aria-hidden="true" />{/snippet}
  <div class="search">
    <div class="search-field">
      <Search size={15} aria-hidden="true" />
      <!-- svelte-ignore a11y_autofocus -->
      <Input class="search-input" autofocus type="search" placeholder={$_("dm.search")} aria-label={$_("dm.search")}
        maxlength={100} spellcheck={false} autocomplete="off" bind:value={query} oninput={queue} />
    </div>
    {#if error}<p class="form-error" role="alert">{error}</p>{/if}
    {#if results}
      {#if results.length}
        <ul class="results" aria-label={$_("dm.matchingMessages")}>
          {#each results as result (result.message.key)}
            {@const { message, contact } = result}
            <li>
              <button type="button" class="result" onclick={() => show(result)}>
                <span class="result-meta">
                  <strong class="truncate">{contact.name}</strong>
                  <time datetime={new Date(message.createdAt).toISOString()}>
                    {new Date(message.createdAt).toLocaleDateString($locale)}, {$messageTime.format(message.createdAt)}
                  </time>
                </span>
                <span class="result-text">
                  {sender(result)}:
                  {#each matchParts(message.text.length > 240 ? snippet(message.text, searched) : message.text, searched) as part, index (index)}
                    {#if part.match}<mark>{part.text}</mark>{:else}{part.text}{/if}
                  {/each}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="hint" role="status">{$_("dm.noResults", { query: searched })}</p>
      {/if}
    {/if}
  </div>
</Modal>

<style>
  .search { display: grid; gap: 8px; min-width: 0; }
  .search-field { position: relative; }
  .search-field > :global(svg) {
    position: absolute;
    top: 50%;
    left: 10px;
    transform: translateY(-50%);
    color: var(--muted-foreground);
    pointer-events: none;
  }
  .search-field :global(.search-input) { padding-left: 32px; }
  .results {
    display: grid;
    gap: 3px;
    max-height: min(50vh, 26rem);
    padding: 4px;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--card);
  }
  .result {
    display: grid;
    gap: 2px;
    width: 100%;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    text-align: start;
  }
  .result:hover, .result:focus-visible { background: var(--control-hover); }
  .result:focus-visible { outline-offset: -2px; }
  .result-meta { display: flex; align-items: baseline; gap: 8px; min-width: 0; }
  .result-meta time { flex: 0 0 auto; margin-inline-start: auto; color: var(--muted-foreground); font-size: var(--type-caption); }
  .result-text {
    display: -webkit-box;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: var(--type-small);
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }
  .result-text mark { border-radius: 2px; background: color-mix(in srgb, var(--primary) 30%, transparent); color: var(--foreground); }
  .hint { margin: 0; color: var(--muted-foreground); font-size: var(--type-small); line-height: 1.4; }
</style>
