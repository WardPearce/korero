<script lang="ts" generics="Value extends string">
  import { _ } from "#lib/i18n";
  import * as Select from "#lib/components/ui/select/index.js";

  let { label, options, value = $bindable(), placeholder, disabled = false, hideLabel = false }: {
    label: string;
    options: readonly { value: Value; label: string; disabled?: boolean; depth?: number }[];
    value?: Value;
    placeholder?: string;
    disabled?: boolean;
    hideLabel?: boolean;
  } = $props();

  const id = $props.id();
  const selectedLabel = $derived(options.find((option) => option.value === value)?.label);

  function changeValue(next: string) {
    const option = options.find((option) => option.value === next);
    if (option && !option.disabled) value = option.value;
  }
</script>

<div class="grid min-w-0 gap-1">
  <label for={id} class={hideLabel ? "sr-only" : "text-sm font-medium"}>{label}</label>
  <Select.Root type="single" {disabled} items={[...options]}
    bind:value={() => value ?? "", changeValue}>
    <Select.Trigger {id} class="w-full min-w-0 text-left">
      <span class="truncate">{selectedLabel ?? placeholder ?? $_("fields.select.placeholder")}</span>
    </Select.Trigger>
    <Select.Content class="app-select-content" align="start">
      {#each options as option (option.value)}
        <Select.Item value={option.value} label={option.label} disabled={option.disabled}
          aria-label={option.depth ? $_("fields.select.level", { label: option.label, level: option.depth + 1 }) : undefined}
          style={option.depth ? `padding-inline-start: calc(0.375rem + ${option.depth} * min(0.625rem, 2vi))` : undefined}
          class="[&>span:last-child]:min-w-0 [&>span:last-child]:shrink [&>span:last-child]:whitespace-normal [&>span:last-child]:wrap-anywhere" />
      {/each}
    </Select.Content>
  </Select.Root>
</div>
