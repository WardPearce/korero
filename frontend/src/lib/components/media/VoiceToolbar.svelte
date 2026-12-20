<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import { ChevronDown, Hand, HeadphoneOff, Headphones, Mic, MicOff, Moon, Pencil, PhoneOff, PictureInPicture2, Speaker, X } from "@lucide/svelte";
  import { Button, buttonVariants } from "#lib/components/ui/button/index.js";
  import * as DropdownMenu from "#lib/components/ui/dropdown-menu/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { desktopApp } from "#lib/connection/client";
  import { getAudioSettings } from "#lib/media/audio.svelte";
  import { speakerphone } from "#lib/media/speakerphone.svelte";
  import { getWorkspace } from "#lib/workspace";
  import QuickAudio from "./QuickAudio.svelte";
  import WhisperControls from "./WhisperControls.svelte";
  import ActivityToolbarButton from "#lib/activities/ActivityToolbarButton.svelte";

  let { onleave }: { onleave?: () => void } = $props();

  const workspace = getWorkspace();
  const audio = getAudioSettings();
  const isDesktop = desktopApp();
  // A voice session keeps its own server even when another one is focused.
  const voice = $derived(workspace.activeVoice);
  const view = $derived(voice?.view ?? workspace.view);
  const origin = $derived(voice?.origin ?? workspace.serverOrigin);
  const snapshot = $derived(view.snapshot);
  const pending = $derived(workspace.pending);
  const ownMember = $derived(snapshot?.members.find((member) => member.connectionId === snapshot?.connectionId));
  // Deafening also silences the microphone, so the mic reads as muted while deafened.
  const micMuted = $derived(Boolean(ownMember?.muted || ownMember?.adminMuted || ownMember?.deafened || ownMember?.adminDeafened ||
    ownMember?.canTalk === false));
  const cannotTalk = $derived(ownMember?.canTalk === false);
  const canSetAfk = $derived(workspace.canSetVoicePresence("afk"));
  const currentAfkMessage = $derived(ownMember?.afk ? ownMember.afkMessage ?? "" : "");
  const afkPresets = $derived([
    $_("voice.afkPresets.beRightBack"),
    $_("voice.afkPresets.grabbingFood"),
    $_("voice.afkPresets.onCall"),
    $_("voice.afkPresets.inMeeting"),
    $_("voice.afkPresets.steppedAway"),
  ]);

  let afkFormOpen = $state(false);
  let afkMessage = $state("");
  let afkFormOrigin = $state("");
  let talkFormOpen = $state(false);
  let talkMessage = $state("");

  function showAfkForm() {
    workspace.actionError = "";
    afkFormOrigin = origin;
    afkMessage = ownMember?.afkMessage ?? "";
    afkFormOpen = true;
  }

  function showTalkForm() {
    workspace.actionError = "";
    talkMessage = "";
    talkFormOpen = true;
  }

  async function sendTalkRequest(event: SubmitEvent) {
    event.preventDefault();
    if (await workspace.requestTalk({ message: talkMessage })) talkFormOpen = false;
  }

  async function saveAfkMessage(event: SubmitEvent) {
    event.preventDefault();
    if (!canSetAfk || afkFormOrigin !== origin) return;
    if (await workspace.setVoicePresence("afk", true, afkMessage.trim())) {
      afkFormOpen = false;
    }
  }
</script>

<div class={["voice-toolbar", { talking: audio.talking }]} role="group" aria-label={$_("voice.controls")}>
  <div class="voice-split" role="group" aria-label={$_("audio.devices.microphone")}>
    <IconButton label={cannotTalk && !ownMember?.muted && !ownMember?.deafened ? $_("voice.cannotTalk")
      : ownMember?.muted || ownMember?.deafened ? $_("voice.unmute") : $_("voice.mute")}
      disabled={!workspace.canSetVoicePresence("muted") || cannotTalk}
      active={micMuted}
      onclick={() => workspace.setVoicePresence("muted")}>
      {#if micMuted}<MicOff size={18} style={cannotTalk ? "color: var(--warning)" : ""} aria-hidden="true" />{:else}<Mic size={18} aria-hidden="true" />{/if}
    </IconButton>
    <QuickAudio direction="input" />
  </div>
  {#if cannotTalk}
    {#if ownMember?.talkRequest}
      <Tooltip text={$_("voice.cancelTalkRequest")}>{#snippet child({ props })}
        <Button {...props} variant="outline" type="button" aria-pressed="true" disabled={Boolean(pending)}
          onclick={() => workspace.requestTalk({ cancel: true })}>
          <Hand size={16} aria-hidden="true" />
        </Button>
      {/snippet}</Tooltip>
    {:else}
      <div class="voice-request" role="group" aria-label={$_("voice.requestTalk")}>
        <Tooltip text={$_("voice.requestTalk")}>{#snippet child({ props })}
          <Button {...props} variant="outline" type="button" class="request-main" disabled={Boolean(pending)}
            onclick={() => workspace.requestTalk({})}>
            <Hand size={16} aria-hidden="true" />
          </Button>
        {/snippet}</Tooltip>
        <DropdownMenu.Root>
          <DropdownMenu.Trigger disabled={Boolean(pending)} aria-label={$_("voice.requestTalkWithMessage")}
            class="request-menu {buttonVariants({ variant: 'outline', size: 'icon' })}">
            <ChevronDown aria-hidden="true" />
          </DropdownMenu.Trigger>
          <DropdownMenu.Content align="start">
            <DropdownMenu.Item onSelect={showTalkForm}>{$_("voice.requestTalkWithMessage")}</DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Root>
      </div>
    {/if}
  {/if}
  <div class="voice-split" role="group" aria-label={$_("audio.devices.playback")}>
    <IconButton label={ownMember?.adminDeafened ? $_("voice.serverDeafened") : ownMember?.deafened ? $_("voice.undeafen") : $_("voice.deafen")}
      disabled={!workspace.canSetVoicePresence("deafened")}
      active={Boolean(ownMember?.deafened || ownMember?.adminDeafened)}
      onclick={() => workspace.setVoicePresence("deafened")}>
      {#if ownMember?.deafened || ownMember?.adminDeafened}<HeadphoneOff size={18} aria-hidden="true" />{:else}<Headphones size={18} aria-hidden="true" />{/if}
    </IconButton>
    <QuickAudio direction="output" />
  </div>
  {#if speakerphone.available() && voice}
    <IconButton label={$_("voice.speaker")}
      active={speakerphone.on} onclick={() => speakerphone.toggle()}>
      <Speaker size={18} aria-hidden="true" />
    </IconButton>
  {/if}
  {#if workspace.mobileVoice}<ActivityToolbarButton compact />{/if}
  {#if onleave}
    <IconButton label={$_("voice.leave")} disabled={Boolean(pending)} onclick={onleave}>
      <PhoneOff size={18} aria-hidden="true" />
    </IconButton>
  {/if}
  <div class="voice-afk" role="group" aria-label={$_("voice.afk")}>
    <Tooltip text={ownMember?.afk ? $_("voice.returnFromAfk") : $_("voice.markAfk")}>{#snippet child({ props })}
      <Button {...props} variant="outline" type="button" class="afk-main" disabled={!canSetAfk}
        aria-pressed={Boolean(ownMember?.afk)}
        onclick={() => workspace.setVoicePresence("afk")}>
        {#if ownMember?.afk}
          <!-- Only one label is displayed at a time, so only one is ever in the accessibility tree. -->
          <span class="afk-full">{$_("voice.afkAway")}</span><span class="afk-short">{$_("voice.afk")}</span>
        {:else}{$_("voice.afk")}{/if}
      </Button>
    {/snippet}</Tooltip>
    <DropdownMenu.Root>
      <DropdownMenu.Trigger disabled={!canSetAfk} aria-label={$_("voice.afkOptions")} class="afk-menu {buttonVariants({ variant: "outline", size: "icon" })}">
        <ChevronDown aria-hidden="true" />
      </DropdownMenu.Trigger>
      <DropdownMenu.Content align="start" class={isDesktop ? "w-auto min-w-48 max-w-[calc(100vw-1rem)]" : undefined}>
        {#if isDesktop}
          <DropdownMenu.RadioGroup value={currentAfkMessage}>
            <DropdownMenu.GroupHeading>{$_("voice.goAfkWithMessage")}</DropdownMenu.GroupHeading>
            {#each afkPresets as message (message)}
              <DropdownMenu.RadioItem value={message} closeOnSelect onSelect={() => workspace.setVoicePresence("afk", true, message)}>
                <Moon aria-hidden="true" /> {message}
              </DropdownMenu.RadioItem>
            {/each}
          </DropdownMenu.RadioGroup>
          <DropdownMenu.Separator />
        {/if}
        <DropdownMenu.Item onSelect={showAfkForm}>
          {#if isDesktop}<Pencil aria-hidden="true" /> {$_("voice.customAfkMessage")}
          {:else}{$_("voice.setAfkMessage")}{/if}
        </DropdownMenu.Item>
        {#if isDesktop && currentAfkMessage}
          <DropdownMenu.Item onSelect={() => workspace.setVoicePresence("afk", true, "")}>
            <X aria-hidden="true" /> {$_("voice.clearAfkMessage")}
          </DropdownMenu.Item>
        {/if}
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  </div>
  {#if isDesktop && voice}
    <IconButton label={$_(workspace.callPopoutOpen ? "call.popout.close" : "call.popout.open")}
      onclick={workspace.toggleCallPopout}>
      <PictureInPicture2 size={18} aria-hidden="true" />
    </IconButton>
  {/if}
  {#if isDesktop && snapshot?.whispers}
    <WhisperControls />
  {/if}
</div>

<Modal bind:open={afkFormOpen} title={$_("voice.afkMessageTitle")} description={$_("voice.afkMessageDescription")} dismissible={pending !== "afk"}>
  {#if workspace.actionError}<p class="form-error" role="alert">{workspace.actionError}</p>{/if}
  <form class="dialog-form" onsubmit={saveAfkMessage}>
    <label>{$_("voice.message")} <Input type="text" maxlength={120} placeholder={$_("common.optional")} autofocus bind:value={afkMessage} /></label>
    <Button variant="default" type="submit" disabled={!canSetAfk || afkFormOrigin !== origin}>
      {ownMember?.afk ? $_("voice.saveMessage") : $_("voice.goAfk")}
    </Button>
  </form>
</Modal>

<Modal bind:open={talkFormOpen} title={$_("voice.talkRequestTitle")} description={$_("voice.talkRequestDescription")}
  dismissible={pending !== "requestTalk"}>
  {#if workspace.actionError}<p class="form-error" role="alert">{workspace.actionError}</p>{/if}
  <form class="dialog-form" onsubmit={sendTalkRequest}>
    <label>{$_("voice.message")} <Input type="text" maxlength={100} placeholder={$_("common.optional")} autofocus bind:value={talkMessage} /></label>
    <Button variant="default" type="submit" disabled={Boolean(pending)}>{$_("voice.sendTalkRequest")}</Button>
  </form>
</Modal>

<style>
  .voice-afk { display: inline-flex; flex: none; }
  .voice-afk :global(.afk-main) { border-start-end-radius: 0; border-end-end-radius: 0; }
  .voice-afk :global(.afk-menu) { margin-inline-start: -1px; border-start-start-radius: 0; border-end-start-radius: 0; }
  .voice-request { display: inline-flex; flex: none; }
  .voice-request :global(.request-main) { border-start-end-radius: 0; border-end-end-radius: 0; }
  .voice-request :global(.request-menu) { margin-inline-start: -1px; border-start-start-radius: 0; border-end-start-radius: 0; }
  .afk-short { display: none; }
  /* A cramped channel pane relies on the pressed styling to show AFK, keeping the toolbar on one row. */
  @container channel-pane (max-width: 300px) {
    .afk-full { display: none; }
    .afk-short { display: inline; }
  }
</style>
