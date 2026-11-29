<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Eye, EyeOff } from "@lucide/svelte";
  import type { HTMLInputAttributes } from "svelte/elements";
  import IconButton from "#lib/components/IconButton.svelte";
  import { Input } from "#lib/components/ui/input/index.js";

  type Props = Pick<HTMLInputAttributes, "autocomplete" | "required" | "minlength" | "maxlength"> & {
    label: string;
    value?: string;
    disabled?: boolean;
  };

  let { label, value = $bindable(), disabled, ...attributes }: Props = $props();

  const id = $props.id();
  let visible = $state(false);
</script>

<div class="grid gap-1">
  <label for={id}>{label}</label>
  <div class="flex items-center gap-1">
    <Input {id} type={visible ? "text" : "password"} autocapitalize="off" spellcheck={false}
      {disabled} bind:value {...attributes} />
    <IconButton label={$_(visible ? "fields.password.hide" : "fields.password.show", { label: label.toLowerCase() })} {disabled}
      onclick={() => { visible = !visible; }}>
      {#if visible}<EyeOff aria-hidden="true" />{:else}<Eye aria-hidden="true" />{/if}
    </IconButton>
  </div>
</div>
