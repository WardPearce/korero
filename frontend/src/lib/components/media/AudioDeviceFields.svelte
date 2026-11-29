<script lang="ts">
  import { _ } from "#lib/i18n";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import AudioLevel from "./AudioLevel.svelte";
  import { getAudioSettings } from "#lib/media/audio.svelte";

  let { direction }: { direction: "input" | "output" } = $props();
  const audio = getAudioSettings();
    const defaultDeviceValue = "system-default";
  let label = $derived($_(direction === "input" ? "audio.devices.microphoneDevice" : "audio.devices.playbackDevice"));
  let levelKey: "inputLevel" | "outputLevel" = $derived(direction === "input" ? "inputLevel" : "outputLevel");
  let devices = $derived(audio.devices?.[direction] ?? []);
  let selected = $derived(audio.profile[direction]);
  let unavailable = $derived(Boolean(selected && !devices.some(({ id }) => id === selected)));
  let disabled = $derived(!audio.available || audio.applying);

  let options = $derived.by(() => {
    const choices = [{ id: "", label: $_("audio.devices.systemDefault"), value: defaultDeviceValue, disabled: false }];
    if (unavailable) {
      const label = $_("audio.devices.unavailable");
      choices.push({ id: selected, label, value: `device:${selected}`, disabled: true });
    }
    const labels = new Set(choices.map(({ label }) => label));
    for (const device of devices) {
      let label = device.label;
      for (let number = 2; labels.has(label); number++) label = $_("audio.devices.duplicate", { label: device.label, number });
      labels.add(label);
      choices.push({ id: device.id, label, value: `device:${device.id}`, disabled: false });
    }
    return choices;
  });
  let selectedValue = $derived(options.find(({ id }) => id === selected)?.value ?? defaultDeviceValue);

  function selectDevice(value: string) {
    const choice = options.find((option) => option.value === value);
    if (choice && !choice.disabled && choice.id !== selected) void audio.update(direction, choice.id);
  }
</script>

<div class="audio-fields">
  <SelectField {label} {options} disabled={disabled || (!devices.length && !selected)}
    bind:value={() => selectedValue, selectDevice} />
  {#if audio.devices && !devices.length}<small>{$_("audio.devices.usingDefault")}</small>{/if}
  {#if audio.devices && unavailable}<small>{$_("audio.devices.usingDefaultUntil")}</small>{/if}
  <AudioLevel setting={levelKey} label={$_(direction === "input" ? "audio.devices.inputLevel" : "audio.devices.outputLevel")} />
</div>
