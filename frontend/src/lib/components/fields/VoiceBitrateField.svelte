<script lang="ts">
  import { _ } from "#lib/i18n";
  import SelectField from "./SelectField.svelte";

  let { label, defaultLabel, defaultBitrate, savedBitrate, value = $bindable(), disabled = false }: {
    label: string;
    defaultLabel: string;
    defaultBitrate?: number;
    savedBitrate?: number | null;
    value: number | null;
    disabled?: boolean;
  } = $props();

  const presets = [32000, 64000, 128000];
  const options = $derived([
    { value: "default", label: defaultBitrate == null ? defaultLabel : $_("fields.bitrate.defaultWithRate", { label: defaultLabel, rate: defaultBitrate / 1000 }) },
    ...presets.map((bitrate) => ({ value: String(bitrate), label: $_("fields.bitrate.rate", { rate: bitrate / 1000 }) })),
    ...(savedBitrate != null && !presets.includes(savedBitrate)
      ? [{ value: String(savedBitrate), label: $_("fields.bitrate.current", { rate: savedBitrate / 1000 }) }]
      : []),
  ]);
</script>

<SelectField {label} {options} {disabled}
  bind:value={() => value == null ? "default" : String(value), (next) => { value = next === "default" ? null : Number(next); }} />
