<script lang="ts">
  import { Ban, Ellipsis, ShieldCheck, X } from "@lucide/svelte";
  import type { DirectContact } from "#lib/chat/contact-routes";
  import { buttonVariants } from "#lib/components/ui/button/index.js";
  import * as Menu from "#lib/components/ui/dropdown-menu/index.js";
  import { _ } from "#lib/i18n";
  import { getWorkspace } from "#lib/workspace";

  let { contact }: { contact: DirectContact } = $props();
  const workspace = getWorkspace();
</script>

<Menu.Root>
  <Menu.Trigger class={buttonVariants({ variant: "outline", size: "icon", class: "shrink-0" })} aria-label={$_("dm.contacts.options")}>
    <Ellipsis size={18} aria-hidden="true" />
  </Menu.Trigger>
  <Menu.Content align="end" sideOffset={8} class="min-w-48">
    <Menu.Item onSelect={() => void workspace.hideDirectContact(contact)}>
      <X size={16} aria-hidden="true" /> {$_("dm.contacts.close")}
    </Menu.Item>
    <Menu.Separator />
    {#if contact.blocked}
      <Menu.Item onSelect={() => void workspace.blockDirectContact(contact, false)}>
        <ShieldCheck size={16} aria-hidden="true" /> {$_("dm.contacts.unblock")}
      </Menu.Item>
    {:else}
      <Menu.Item variant="destructive" onSelect={() => void workspace.blockDirectContact(contact, true)}>
        <Ban size={16} aria-hidden="true" /> {$_("dm.contacts.block")}
      </Menu.Item>
    {/if}
  </Menu.Content>
</Menu.Root>
