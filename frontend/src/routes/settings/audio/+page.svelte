<script lang="ts">
  import { _ } from "#lib/i18n";
  import { resolve } from "$app/paths";
  import { Button } from "#lib/components/ui/button/index.js";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { AudioLines, Gamepad2, Headphones, Keyboard, Radio, SlidersHorizontal } from "@lucide/svelte";
  import GameVolumeFields from "#lib/activities/GameVolumeFields.svelte";
  import { onMount } from "svelte";
  import AudioDeviceFields from "#lib/components/media/AudioDeviceFields.svelte";
  import AudioLevel from "#lib/components/media/AudioLevel.svelte";
  import AudioMeter from "#lib/components/media/AudioMeter.svelte";
  import { getAudioSettings } from "#lib/media/audio.svelte";
  import { microphoneProcessor } from "#lib/media/desktop-audio";
  import type { AudioPreferences } from "#lib/preferences";
  import { getWorkspace } from "#lib/workspace";

  const audio = getAudioSettings();
  const workspace = getWorkspace();
  let inVoice = $derived(Boolean(workspace.view.snapshot?.channelId));
  let disabled = $derived(!audio.available || audio.applying);
  const inputModes = [
    { mode: "automatic", value: "Automatic voice activation", label: "settings.audio.modes.automatic" },
    { mode: "open", value: "Open microphone", label: "settings.audio.modes.open" },
    { mode: "activity", value: "Voice activity", label: "settings.audio.modes.activity" },
    { mode: "pushToTalk", value: "Push-to-talk", label: "settings.audio.modes.pushToTalk" },
    { mode: "toggleToTalk", value: "Toggle-to-talk", label: "settings.audio.modes.toggleToTalk" },
  ] as const;
  let inputMode = $derived(inputModes.find(({ mode }) => mode === audio.profile.transmitMode)?.value ?? inputModes[0].value);
  let monitorStream: MediaStream | undefined = $state();
  let monitorContext: AudioContext | undefined;
  let monitorProcessor = $state.raw<AudioWorkletNode>();
  let monitorStart = $state.raw<AbortController>();
  let liveLevel = $state(0);
  let liveTransmitting = $state(false);
  let automaticTransmitting = $state(false);
  let thresholdPreview = $state<number>();
  let activityThreshold = $derived(thresholdPreview ?? audio.profile.activityThreshold);
  let monitorError = $state("");
  let monitorFrame = 0;
  let belowSince = 0;
  let mutedForPreview = false;

  const monitorProfile = $derived.by((): AudioPreferences => {
    const profile = audio.profile;
    const automatic = profile.transmitMode === "automatic";
    return {
      ...profile,
      transmitMode: automatic ? "automatic" : "open",
      inputLevel: automatic ? profile.inputLevel : 100,
      noiseGate: false,
    };
  });

  $effect(() => {
    monitorProcessor?.port.postMessage(monitorProfile);
  });

  function selectInputMode(value: string) {
    const choice = inputModes.find((option) => option.value === value);
    if (choice && choice.mode !== audio.profile.transmitMode) void audio.update("transmitMode", choice.mode);
  }

  const processing = [
    { key: "noiseSuppression", label: "settings.audio.noiseSuppression", description: "settings.audio.noiseSuppressionHint" },
    { key: "automaticGain", label: "settings.audio.automaticGain", description: "settings.audio.automaticGainHint" },
    { key: "echoCancellation", label: "settings.audio.echoCancellation", description: "settings.audio.echoCancellationHint" },
  ] as const;

  async function toggleMonitor() {
    if (monitorStream) { stopMonitor(); return; }
    if (monitorStart) return;
    const start = new AbortController();
    monitorStart = start;
    monitorError = "";
    let stream: MediaStream | undefined;
    let context: AudioContext | undefined;
    let processor: AudioWorkletNode | undefined;
    try {
      if (inVoice) {
        const ownMember = workspace.view.snapshot?.members.find((member) => member.connectionId === workspace.view.snapshot?.connectionId);
        if (!ownMember) throw new Error($_("settings.audio.muteStateError"));
        if (!ownMember.muted && !ownMember.adminMuted) {
          if (!await workspace.run("mute", "set_presence", { muted: true, deafened: null })) {
            throw new Error(workspace.actionError || $_("settings.audio.muteError"));
          }
          if (start.signal.aborted) {
            void workspace.run("mute", "set_presence", { muted: false, deafened: null });
            return;
          }
          mutedForPreview = true;
        }
      }
      // The monitor plays its own input, which echo cancellation would suppress.
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          deviceId: audio.profile.input ? { exact: audio.profile.input } : undefined,
          echoCancellation: false,
          noiseSuppression: false,
          autoGainControl: false,
        },
      });
      if (start.signal.aborted) return;
      context = new AudioContext();
      if (audio.profile.output) {
        try {
          await (context as AudioContext & { setSinkId?: (sinkId: string) => Promise<void> })
            .setSinkId?.(audio.profile.output);
        } catch { /* Fall back to the system output. */ }
      }
      await context.resume();
      processor = await microphoneProcessor(context, monitorProfile, false, true);
      if (start.signal.aborted) return;
      const source = context.createMediaStreamSource(stream);
      const analyser = context.createAnalyser();
      analyser.fftSize = 512;
      source.connect(analyser);
      processor.port.onmessage = ({ data }: MessageEvent<boolean>) => { automaticTransmitting = data; };
      source.connect(processor).connect(context.destination);
      monitorStream = stream;
      monitorContext = context;
      monitorProcessor = processor;
      const samples = new Uint8Array(analyser.fftSize);
      const updateMeter = () => {
        analyser.getByteTimeDomainData(samples);
        let peak = 0;
        for (const sample of samples) peak = Math.max(peak, Math.abs(sample - 128) / 128);
        liveLevel = Math.round(peak * 100);
        const overThreshold = peak >= audio.profile.activityThreshold / 100;
        if (audio.profile.transmitMode === "activity") {
          if (overThreshold) { liveTransmitting = true; belowSince = 0; }
          else if (liveTransmitting) {
            belowSince ||= performance.now();
            if (performance.now() - belowSince >= audio.profile.activityHoldMs) liveTransmitting = false;
          }
        } else liveTransmitting = audio.profile.transmitMode === "open" || audio.talking;
        monitorFrame = requestAnimationFrame(updateMeter);
      };
      updateMeter();
    } catch (error) {
      if (!start.signal.aborted) {
        if (mutedForPreview) { mutedForPreview = false; void workspace.run("mute", "set_presence", { muted: false, deafened: null }); }
        monitorError = error instanceof Error ? error.message : $_("settings.audio.microphoneError");
      }
    } finally {
      if (monitorStart === start) monitorStart = undefined;
      if (stream !== monitorStream) stream?.getTracks().forEach((track) => track.stop());
      if (context !== monitorContext) void context?.close();
      if (processor !== monitorProcessor) processor?.port.close();
    }
  }

  function stopMonitor() {
    monitorStart?.abort();
    monitorStart = undefined;
    cancelAnimationFrame(monitorFrame);
    monitorStream?.getTracks().forEach((track) => track.stop());
    monitorProcessor?.port.close();
    void monitorContext?.close();
    monitorStream = undefined;
    monitorProcessor = undefined;
    monitorContext = undefined;
    liveLevel = 0;
    liveTransmitting = false;
    automaticTransmitting = false;
    belowSince = 0;
    if (mutedForPreview) {
      mutedForPreview = false;
      void workspace.run("mute", "set_presence", { muted: false, deafened: null });
    }
  }

  onMount(() => { void audio.refreshDevices(); return stopMonitor; });
</script>

<svelte:head><title>{$_("settings.audio.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header"><div class="heading-icon"><Headphones size={19} aria-hidden="true" /></div><h1>{$_("settings.audio.title")}</h1></header>
  <div class="workspace settings-content">
    {#if !audio.available}
      <p class="notice" role="status">{$_("settings.audio.desktopOnly")}</p>
    {:else if audio.error || audio.deviceError}
      <p class="notice" role="status">{audio.error || audio.deviceError}</p>
    {/if}

    <section class="settings-card" aria-labelledby="audio-devices">
      <div class="settings-row">
        <h2 id="audio-devices"><Headphones size={16} aria-hidden="true" /> {$_("settings.audio.devices")}</h2>
        <Button variant="outline" disabled={!audio.available} onclick={() => audio.refreshDevices()}>{$_("settings.audio.refreshDevices")}</Button>
      </div>
      <div class="audio-device-grid">
        <AudioDeviceFields direction="input" />
        <AudioDeviceFields direction="output" />
      </div>
    </section>

    <section class="settings-card" aria-labelledby="audio-transmission">
      <div class="settings-row">
        <div class="settings-heading">
          <h2 id="audio-transmission"><Radio size={16} aria-hidden="true" /> {$_("settings.audio.transmission")}</h2>
          {#if inVoice}<p class="field-hint">{$_("settings.audio.previewMuted")}</p>{/if}
        </div>
        <Button variant="outline" disabled={disabled || Boolean(monitorStart) || typeof navigator === "undefined" || !navigator.mediaDevices} onclick={toggleMonitor}>
          <AudioLines size={15} aria-hidden="true" /> {monitorStream ? $_("settings.audio.stopListening") : $_("settings.audio.listen")}
        </Button>
      </div>
      {#if monitorError}<p class="form-error" role="alert">{monitorError}</p>{/if}
      <SelectField label={$_("settings.audio.inputMode")} options={inputModes.map((option) => ({ ...option, label: $_(option.label) }))} {disabled}
        bind:value={() => inputMode, selectInputMode} />
      {#if audio.profile.transmitMode === "pushToTalk" || audio.profile.transmitMode === "toggleToTalk"}
        <div class="settings-row">
          <p class="field-hint">{audio.profile.transmitMode === "pushToTalk" ? $_("settings.audio.holdHint") : $_("settings.audio.toggleHint")}</p>
          <Button variant="outline" href={resolve("/settings/shortcuts")} data-desktop-only><Keyboard size={16} aria-hidden="true" /> {$_("settings.audio.configureShortcut")}</Button>
        </div>
        {#if audio.talking}
          <p class="field-hint" role="status">{$_("settings.audio.transmitting")}</p>
        {/if}
      {:else if audio.profile.transmitMode === "activity"}
        <AudioLevel setting="activityThreshold" label={$_("settings.audio.activationLevel")} min={1} variant="threshold"
          level={monitorStream ? liveLevel : undefined}
          onpreview={(value) => { thresholdPreview = value; }} />
        <div class="threshold-legend" aria-hidden="true">
          <span><i data-tone="warning"></i>{$_("settings.audio.cutOffBelow", { value: activityThreshold })}</span>
          <span><i data-tone="success"></i>{$_("settings.audio.transmittingAbove", { value: activityThreshold })}</span>
        </div>
        <div class="activity-preview">
          {#if monitorStream}
            <p class="peak-reading">
              <span class="live-state"><i class={["live-dot", { open: liveTransmitting }]}></i>{$_("settings.audio.live", { value: liveLevel })}</span>
              <span role="status">{liveTransmitting ? $_("settings.audio.activityOpen") : $_("settings.audio.activityClosed")}</span>
            </p>
          {:else}
            <p class="field-hint">{$_("settings.audio.previewHint")}</p>
          {/if}
        </div>
      {:else if audio.profile.transmitMode === "automatic"}
        <p class="field-hint">{$_("settings.audio.automaticHint")}</p>
      {/if}
      {#if audio.profile.transmitMode === "activity" || audio.profile.transmitMode === "automatic"}
        <div class="audio-option">
          <AudioLevel setting="activityHoldMs" label={$_("settings.audio.activityHold")} max={1000} step={10} unit="ms" />
          <p class="field-hint">{$_("settings.audio.activityHoldHint")}</p>
        </div>
      {/if}
      {#if monitorStream && audio.profile.transmitMode !== "activity"}
        {@const transmitting = audio.profile.transmitMode === "automatic" ? automaticTransmitting : liveTransmitting}
        <div class="activity-preview">
          <p class="peak-reading">
            <span class="live-state"><i class={["live-dot", { open: transmitting }]}></i>{$_("settings.audio.live", { value: liveLevel })}</span>
            <span role="status" aria-live="polite">{audio.profile.transmitMode === "open"
              ? $_("settings.audio.openTransmitting")
              : audio.profile.transmitMode === "automatic"
                ? transmitting ? $_("settings.audio.transmitting") : $_("settings.audio.automaticWaiting")
                : audio.talking ? $_("settings.audio.talkActive") : $_("settings.audio.talkInactive")}</span>
          </p>
          <AudioMeter level={liveLevel} active={transmitting} label={$_("settings.audio.liveLevel")} />
        </div>
      {/if}
    </section>

    <section class="settings-card" aria-labelledby="audio-processing">
      <h2 id="audio-processing"><SlidersHorizontal size={16} aria-hidden="true" /> {$_("settings.audio.processing")}</h2>
      <div class="processing-options">
        <div class="processing-row">
          <div class="processing-option">
            <Checkbox label={$_("settings.audio.noiseGate")} {disabled}
              bind:checked={() => audio.profile.noiseGate, (checked) => { void audio.update("noiseGate", checked); }} />
            <p class="field-hint">{$_("settings.audio.noiseGateHint")}</p>
          </div>
          {#if audio.profile.noiseGate}
            <div class="processing-details gate-fields">
              <div class="audio-option">
                <AudioLevel setting="gateThresholdDb" label={$_("settings.audio.gateThreshold")} min={-80} max={-5} unit="dBFS" />
                <p class="field-hint">{$_("settings.audio.gateThresholdHint")}</p>
              </div>
              <div class="audio-option">
                <AudioLevel setting="gateAttenuationDb" label={$_("settings.audio.attenuation")} max={60} unit="dB" />
                <p class="field-hint">{$_("settings.audio.attenuationHint")}</p>
              </div>
              <div class="audio-option">
                <AudioLevel setting="gateHoldMs" label={$_("settings.audio.gateHold")} max={1000} step={10} unit="ms" />
                <p class="field-hint">{$_("settings.audio.gateHoldHint")}</p>
              </div>
            </div>
          {/if}
        </div>
        {#each processing as item (item.key)}
          <div class="processing-row">
            <div class="processing-option">
              <Checkbox label={$_(item.label)} {disabled}
                bind:checked={() => audio.profile[item.key], (checked) => { void audio.update(item.key, checked); }} />
              <p class="field-hint">{$_(item.description)}</p>
            </div>
            {#if item.key === "noiseSuppression" && audio.available && audio.profile.noiseSuppression}
              <div class="processing-details processing-option">
                <Checkbox label={$_("settings.audio.deepFilter")} {disabled}
                  bind:checked={() => audio.profile.deepFilter, (checked) => { void audio.update("deepFilter", checked); }} />
                <p class="field-hint">{$_("settings.audio.deepFilterHint")}</p>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    </section>

    <!-- Game volume works without voice audio, so it is available on every platform. -->
    <section class="settings-card" aria-labelledby="audio-games">
      <h2 id="audio-games"><Gamepad2 size={16} aria-hidden="true" /> {$_("settings.audio.gameAudio")}</h2>
      <p class="field-hint">{$_("settings.audio.gameAudioHint")}</p>
      <GameVolumeFields />
    </section>

  </div>
</main>

<style>
  h2 { display: flex; align-items: center; gap: .5rem; }
  .audio-device-grid, .gate-fields { display: grid; gap: var(--settings-padding); }
  .audio-device-grid { grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); }
  .gate-fields { grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr)); }
  .processing-options { container: processing / inline-size; }
  .processing-row + .processing-row { border-block-start: 1px solid var(--border); }
  .processing-row { padding-block: .625rem; }
  .processing-row:first-child { padding-block-start: 0; }
  .processing-row:last-child { padding-block-end: 0; }
  .processing-option, .audio-option, .activity-preview { display: grid; min-width: 0; gap: .25rem; }
  .processing-option :global(.check-control) { font-weight: 600; }
  .processing-option > .field-hint { padding-inline-start: 1.5rem; }
  .processing-details {
    margin-block-start: .5rem;
    margin-inline-start: .5rem;
    padding-inline-start: .875rem;
    border-inline-start: 1px solid var(--border);
  }
  @container processing (min-width: 36rem) {
    .processing-row {
      display: grid;
      grid-template-columns: minmax(0, 15rem) minmax(0, 1fr);
      column-gap: var(--settings-padding);
    }
    .processing-option, .gate-fields { grid-column: 1 / -1; }
    .processing-option {
      grid-template-columns: subgrid;
      align-items: center;
    }
    .processing-option > .field-hint { padding-inline-start: 0; }
  }
  .peak-reading { display: flex; flex-wrap: wrap; justify-content: space-between; gap: .25rem .75rem; font-size: var(--type-small); }
  .live-state { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .live-dot { width: 8px; height: 8px; border-radius: 999px; background: var(--warning); }
  .live-dot.open { background: var(--success); }
  .threshold-legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    margin-block-start: -4px;
    color: var(--muted-foreground);
    font-size: var(--type-caption);
  }
  .threshold-legend span { display: inline-flex; align-items: center; gap: 6px; }
  .threshold-legend i { width: 8px; height: 8px; border-radius: 999px; }
  .threshold-legend i[data-tone="warning"] { background: var(--warning); }
  .threshold-legend i[data-tone="success"] { background: var(--success); }
</style>
