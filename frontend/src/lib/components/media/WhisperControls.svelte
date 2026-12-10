<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Radio } from "@lucide/svelte";
  import { onDestroy, untrack } from "svelte";
  import { BitsConfig } from "bits-ui";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { getAudioSettings } from "#lib/media/audio.svelte";
  import { messageFrom } from "#lib/connection/client";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import ShortcutKey from "#lib/components/fields/ShortcutKey.svelte";
  import { getShortcutSettings } from "#lib/media/shortcut-settings.svelte";
  import { eventCode, isTypingTalkShortcut, matchesTalkShortcut, releasesTalkShortcut, talkShortcutLabel, type ShortcutEvent } from "#lib/media/talk-shortcut";
  import { getWorkspace } from "#lib/workspace";

  interface Route {
    connectionId: string;
    channelId: string;
    targetId: string;
    password?: string;
  }

  const workspace = getWorkspace();
  const audio = getAudioSettings();
  const shortcuts = getShortcutSettings();
  const shortcut = $derived(shortcuts.whisper.shortcut);
  const mode = $derived(shortcuts.whisper.mode);
  let open = $state(false);
  let targetId = $state("");
  let password = $state("");
  let error = $state("");
  let wanted = $state.raw<Route | null>(null);
  let wantedSettings: typeof shortcuts.whisper;
  let busy = $state(false);
  let routed: Route | null = null;
  let acknowledged = false;
  let fields = $state<HTMLElement>();
  const view = $derived(workspace.activeVoice?.view ?? workspace.view);
  const snapshot = $derived(view.snapshot);
  const ownMember = $derived(snapshot?.members.find((member) => member.connectionId === snapshot?.connectionId));
  const channels = $derived(snapshot?.channels.filter((channel) => channel.canWhisperTo) ?? []);
  const target = $derived(channels.find((channel) => channel.id === targetId));
  const canTalk = $derived(view.phase === "online" && view.voice === "active" &&
    Boolean(snapshot?.channelId) && !ownMember?.muted && !ownMember?.deafened && !ownMember?.adminMuted &&
    !ownMember?.adminDeafened && !ownMember?.afk);
  const activeTarget = $derived(view.whisperChannelId);
  const channelOptions = $derived([
    { value: "", label: $_("whisper.chooseChannel") },
    ...channels.map((channel) => ({
      value: channel.id,
      label: snapshot?.channelMembers?.[channel.id]?.length ? channel.name : $_("whisper.emptyChannel", { name: channel.name })
    }))
  ]);
  const modeOptions = $derived([
    { value: "hold" as const, label: $_("settings.audio.modes.pushToTalk") },
    { value: "toggle" as const, label: $_("settings.audio.modes.toggleToTalk") }
  ]);
  const canStart = $derived(canTalk && Boolean(target && snapshot?.channelMembers?.[target.id]?.length &&
    (!target.passwordRequired || password)));
  const incoming = $derived(snapshot?.whispers ?? []);

  function setTarget(id: string) {
    targetId = id;
    password = "";
    error = "";
  }

  async function routeVoice() {
    if (busy) return;
    busy = true;
    try {
      while (wanted !== routed) {
        const next = wanted;
        if (next) {
          try {
            audio.voice.setWhisperTalking(true);
            await audio.voice.setWhisper(next.connectionId, next.channelId, next.targetId, next.password);
            routed = next;
          } catch (failure) {
            error = messageFrom(failure);
            wanted = null;
            audio.voice.setWhisperTalking(false);
          }
        } else if (routed) {
          const { connectionId, channelId } = routed;
          routed = null;
          acknowledged = false;
          try {
            await audio.voice.setWhisper(connectionId, channelId);
          } catch (failure) {
            if (snapshot?.connectionId === connectionId && snapshot.channelId === channelId) error = messageFrom(failure);
          }
        }
      }
    } finally {
      busy = false;
    }
  }

  function start() {
    if (wanted || busy || !canStart || !target || !snapshot?.channelId) return;
    error = "";
    wantedSettings = shortcuts.whisper;
    wanted = { connectionId: snapshot.connectionId, channelId: snapshot.channelId, targetId: target.id,
      password: target.passwordRequired ? password : undefined };
    void routeVoice();
  }

  function stop() {
    if (!wanted && !routed && !busy) return;
    wanted = null;
    audio.voice.setWhisperTalking(false);
    void routeVoice();
  }

  function toggle() {
    if (wanted) stop();
    else start();
  }

  const global = $derived(shortcuts.globalIds.has("whisper"));

  $effect(() => shortcuts.onGlobal((id, pressed) => {
    if (id !== "whisper") return;
    if (mode === "hold") {
      if (pressed) start();
      else stop();
    } else if (pressed) toggle();
  }));

  function keyDown(event: ShortcutEvent) {
    if (event instanceof MouseEvent && !eventCode(event)) return;
    if (("repeat" in event && event.repeat) || event.defaultPrevented || !matchesTalkShortcut(event, shortcut) || isTypingTalkShortcut(event, shortcut)) return;
    if (["pushToTalk", "toggleToTalk"].includes(audio.profile.transmitMode) && matchesTalkShortcut(event, audio.profile.talkShortcut)) {
      error = $_("whisper.shortcutConflict");
      return;
    }
    if (!wanted && !canStart) return;
    event.preventDefault();
    if (mode === "toggle") toggle();
    else start();
  }

  function keyUp(event: ShortcutEvent) {
    if (mode === "hold" && releasesTalkShortcut(event, shortcut)) stop();
  }

  function pointerDown(event: PointerEvent) {
    if (mode !== "hold" || event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    start();
  }

  function buttonKey(event: KeyboardEvent, down: boolean) {
    if (mode !== "hold" || (event.code !== "Space" && event.code !== "Enter")) return;
    event.preventDefault();
    if (!down) stop();
    else if (!event.repeat) start();
  }

  function endHold() {
    if (mode === "hold") stop();
  }

  $effect(() => {
    if (!wanted) return;
    if (activeTarget === wanted.targetId) acknowledged = true;
    if (wantedSettings !== shortcuts.whisper || !canTalk ||
        snapshot?.connectionId !== wanted.connectionId || snapshot.channelId !== wanted.channelId ||
        (acknowledged && !busy && !activeTarget)) untrack(stop);
  });

  onDestroy(stop);
</script>

<svelte:window onkeydown={keyDown} onkeyup={keyUp} onmousedown={keyDown} onmouseup={keyUp} onblur={() => { if (!global) stop(); }} />

<IconButton label={activeTarget ? $_("whisper.whisperingTo", { name: target?.name ?? $_("whisper.channel") }) : $_("whisper.whisperAnother")}
  active={Boolean(activeTarget)} disabled={!canTalk && !activeTarget} onclick={() => { open = true; }}>
  <Radio size={18} aria-hidden="true" />
</IconButton>

{#if incoming.length}
  <span class="whisper-status" role="status">{$_("whisper.from", { names: incoming.map(({ from }) => from).join(", ") })}</span>
{/if}
{#if activeTarget && target}
  <span class="whisper-status" role="status">{$_("whisper.whisperingTo", { name: target.name })}</span>
{/if}
{#if error && !open}
  <span class="whisper-status" role="alert">{error}</span>
{/if}

<Modal bind:open title={$_("whisper.title")} description={$_("whisper.description")}>
  <div class="whisper-fields" bind:this={fields}>
    {#if fields}
      <BitsConfig defaultPortalTo={fields}>
        <SelectField label={$_("whisper.target")} options={channelOptions} placeholder={$_("whisper.chooseChannel")}
          disabled={busy || Boolean(wanted)} bind:value={() => targetId, setTarget} />
        {#if target?.passwordRequired}
          <label>{$_("channelForm.password")}
            <Input type="password" bind:value={password} maxlength={128} disabled={busy || Boolean(wanted)} />
          </label>
        {/if}
        <SelectField label={$_("whisper.activation")} options={modeOptions}
          disabled={!shortcuts.ready || shortcuts.saving || busy || Boolean(wanted)}
          bind:value={() => mode, (value) => { void shortcuts.setWhisper({ mode: value }); }} />
        <ShortcutKey label={$_("shortcuts.whisperShortcut")} {shortcut} disabled={!shortcuts.ready || shortcuts.saving || busy || Boolean(wanted)}
          onchange={(value) => { void shortcuts.setWhisper({ shortcut: value }); }} />
        <p class="field-hint">
          {mode === "hold" ? $_("whisper.hold") : $_("whisper.press")} <kbd>{talkShortcutLabel(shortcut)}</kbd> {global ? $_("whisper.anywhere") : $_("whisper.whileFocused")}
        </p>
        {#if error}<p class="notice" role="alert">{error}</p>{/if}
        {#if shortcuts.error}<p class="notice" role="alert">{shortcuts.error}</p>{/if}
        <div class="dialog-actions">
          <Button variant={wanted ? "destructive" : "default"} disabled={!wanted && (busy || !canStart)}
            onpointerdown={pointerDown} onpointerup={endHold} onpointercancel={endHold} onlostpointercapture={endHold}
            onkeydown={(event) => buttonKey(event, true)} onkeyup={(event) => buttonKey(event, false)}
            onclick={() => { if (mode === "toggle") toggle(); }}>
            {busy ? (wanted ? $_("connect.connecting") : $_("whisper.stopping"))
              : mode === "toggle" ? (wanted ? $_("whisper.stop") : $_("whisper.start")) : (wanted ? $_("whisper.whispering") : $_("whisper.holdToWhisper"))}
          </Button>
        </div>
      </BitsConfig>
    {/if}
  </div>
</Modal>

<style>
  .whisper-fields { display: grid; gap: .75rem; }
  .whisper-fields label { display: grid; gap: .35rem; }
  .whisper-status { flex: 1 0 100%; font-size: .8rem; color: var(--muted-foreground); overflow-wrap: anywhere; }
</style>
