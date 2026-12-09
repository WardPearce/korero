<script lang="ts">
  import { Ban, ChevronDown, MessageCircle, Search, ShieldAlert, ShieldCheck, UserRound, X } from "@lucide/svelte";
  import ContextActions from "#lib/components/ContextActions.svelte";
  import ContactSearch from "./ContactSearch.svelte";
  import * as Menu from "#lib/components/ui/context-menu/index.js";
  import { _ } from "#lib/i18n";
  import { getWorkspace } from "#lib/workspace";

  const workspace = getWorkspace();
  let searching = $state(false);
</script>

<details class="contacts" open>
  <summary>
    <UserRound size={16} class="text-muted-foreground" aria-hidden="true" />
    <span class="contact-title truncate">{$_("dm.contacts.title")}</span>
    <ChevronDown size={14} class="contact-chevron text-muted-foreground" aria-hidden="true" />
  </summary>
  {#if workspace.allContacts.length}
    <div class="contact-search-wrap">
      <button type="button" class="contact-search" aria-haspopup="dialog" onclick={() => { searching = true; }}>
        <Search size={14} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate text-start">{$_("dm.searchLabel")}</span>
      </button>
    </div>
  {/if}
  {#if workspace.contacts.length}
    <ul class="contact-list">
      {#each workspace.contacts as contact (contact.key)}
        {@const serverLocal = !contact.key.startsWith("key:") ? contact.routes[0] : undefined}
        {@const selected = workspace.roomView === "contact" && workspace.contact?.key === contact.key}
        <li>
          <ContextActions>
            {#snippet trigger(props)}
              <button {...props} type="button" class="contact-row" aria-current={selected ? "true" : undefined}
                onclick={() => workspace.showContact(contact)}>
                <span class="contact-presence" data-online={contact.online} aria-hidden="true"></span>
                <span class="sr-only">{$_(contact.online ? "dm.online" : "dm.offline")}</span>
                <span class="contact-name min-w-0 flex-1 truncate text-start">{contact.name}</span>
                {#if contact.blocked}<Ban size={13} class="text-muted-foreground" aria-label={$_("dm.contacts.blocked")} />{/if}
                {#if serverLocal?.keyChanged}<ShieldAlert size={15} aria-label={$_("dm.conversation.identityChanged")} />{/if}
                {#if contact.unread}<span class="unread" aria-label={$_("dm.unread", { count: contact.unread })}>{contact.unread}</span>{/if}
              </button>
            {/snippet}
            {#snippet content()}
              <Menu.Item onSelect={() => workspace.showContact(contact)}>
                <MessageCircle /> {$_("member.directMessage")}
              </Menu.Item>
              <Menu.Item onSelect={() => void workspace.hideDirectContact(contact)}><X size={16} aria-hidden="true" /> {$_("dm.contacts.close")}</Menu.Item>
              <Menu.Separator />
              {#if contact.blocked}
                <Menu.Item onSelect={() => void workspace.blockDirectContact(contact, false)}><ShieldCheck size={16} aria-hidden="true" /> {$_("dm.contacts.unblock")}</Menu.Item>
              {:else}
                <Menu.Item variant="destructive" onSelect={() => void workspace.blockDirectContact(contact, true)}><Ban size={16} aria-hidden="true" /> {$_("dm.contacts.block")}</Menu.Item>
              {/if}
            {/snippet}
          </ContextActions>
        </li>
      {/each}
    </ul>
  {:else}<p>{$_("dm.contacts.empty")}</p>{/if}
</details>

{#if searching}<ContactSearch bind:open={searching} />{/if}

<style>
  .contacts { margin-block-start: 1rem; border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--background); }
  summary {
    display: grid;
    grid-template-columns: 1rem minmax(0, 1fr) 1rem;
    align-items: center;
    gap: .5rem;
    min-block-size: 2.5rem;
    padding: .5rem .625rem;
    border-radius: var(--radius-md);
    cursor: pointer;
    list-style: none;
    font-size: var(--type-small);
    font-weight: 600;
  }
  .contacts[open] > summary { border-end-start-radius: 0; border-end-end-radius: 0; }
  summary:hover { background: var(--control-hover); }
  summary::-webkit-details-marker { display: none; }
  summary :global(.contact-chevron) { justify-self: center; }
  details:not([open]) > summary :global(.contact-chevron) { transform: rotate(-90deg); }
  .contact-search-wrap { padding: .375rem; border-block-start: 1px solid var(--border); }
  .contact-search {
    display: flex;
    align-items: center;
    gap: .5rem;
    width: 100%;
    min-block-size: 2rem;
    padding: .25rem .5rem;
    border: 1px solid var(--input);
    border-radius: var(--radius-sm);
    background: var(--muted);
    color: var(--muted-foreground);
    font-size: var(--type-small);
    cursor: text;
    transition: border-color .15s, background-color .15s;
  }
  .contact-search:hover { border-color: var(--muted-foreground); background: var(--control-hover); }
  .contact-list { display: grid; gap: .125rem; padding: .25rem; border-block-start: 1px solid var(--border); }
  p { padding: .625rem .625rem .75rem; border-block-start: 1px solid var(--border); font-size: var(--type-small); color: var(--muted-foreground); }
  .contact-row {
    display: flex;
    align-items: center;
    gap: .5rem;
    width: 100%;
    min-block-size: 2.25rem;
    border-radius: var(--radius-sm);
    padding: .375rem;
    font-size: var(--type-small);
  }
  .contact-row:hover { background: var(--control-hover); }
  .contact-row[aria-current] { background: color-mix(in srgb, var(--primary) 14%, var(--background)); }
  :is(summary, .contact-row, .contact-search):focus-visible { outline: var(--focus-ring); outline-offset: -2px; }
  .contact-presence { flex: none; width: .5rem; height: .5rem; margin-inline: .25rem; border-radius: 50%; background: var(--muted-foreground); }
  .contact-presence[data-online="true"] { background: var(--success); }
  .unread { flex: none; min-width: 1.125rem; border-radius: 999px; background: var(--primary); color: var(--primary-foreground); padding-inline: .25rem; font-size: var(--type-caption); font-variant-numeric: tabular-nums; text-align: center; }
  @media (pointer: coarse) {
    summary, .contact-row, .contact-search { min-block-size: 2.75rem; }
  }
</style>
