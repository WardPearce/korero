<script lang="ts">
  import { _ } from "#lib/i18n";
  import { BitsConfig, Switch } from "bits-ui";
  import { Smile, X } from "@lucide/svelte";
  import { untrack } from "svelte";
  import EmojiPicker from "#lib/components/EmojiPicker.svelte";
  import ChannelPermissions from "./ChannelPermissions.svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import VoiceBitrateField from "#lib/components/fields/VoiceBitrateField.svelte";
  import { Button, buttonVariants } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { Textarea } from "#lib/components/ui/textarea/index.js";
  import { groupChannelsByParent } from "#lib/channel-tree";
  import type { Channel } from "#lib/connection/client";
  import { getWorkspace } from "#lib/workspace";

  let { editing, onsaved }: {
    editing: Channel | null;
    onsaved: () => void;
  } = $props();

  const workspace = getWorkspace();
  const view = $derived(workspace.view);
  const pending = $derived(workspace.pending);
  const actionError = $derived(workspace.actionError);
  const channelFormOrigin = workspace.serverOrigin;

  const encryptionId = $props.id();
  let e2ee = $state(true);
  let channelForm = $state<HTMLFormElement>();
  let newChannelName = $state(untrack(() => editing?.name ?? ""));
  let channelDescription = $state(untrack(() => editing?.description ?? ""));
  let channelCapacity = $state<number | undefined>(untrack(() => editing?.capacity ?? undefined));
  let parentChannelId = $state(untrack(() => editing?.parentId ?? ""));
  let newChannelPassword = $state("");
  let removeChannelPassword = $state(false);
  let backgroundImageUrl = $state(untrack(() => editing?.backgroundImageUrl ?? ""));
  let channelIcon = $state(untrack(() => editing?.icon ?? ""));
  let iconPickerOpen = $state(false);
  let channelAudioBitrate = $state<number | null>(untrack(() => editing?.audioBitrate ?? null));
  let neededTalkPower = $state<number | undefined>(untrack(() => editing?.neededTalkPower ?? 0));
  let rolePermissions = $state<ChannelPermissions>();
  let tab = $state<"overview" | "roles">("overview");

  let snapshot = $derived(view.snapshot);
  let online = $derived(view.phase === "online");
  let canSetAudioBitrate = $derived(workspace.channelAudioQuality && (editing
    ? editing.canSetAudioBitrate
    : snapshot?.serverPermissions.includes("manageSettings")));
  let canSetChannelAccess = $derived(editing?.canSetPassword !== false);
    const topLevelValue = "top-level";
  const parentOptions = $derived.by(() => {
    const channelsByParent = groupChannelsByParent(snapshot?.channels ?? []);
    const options = [{ id: "", label: $_("channelForm.topLevel"), value: topLevelValue, depth: 0 }];
    const labels = new Set([options[0].label]);

    function appendChildren(parentId: string | null, depth: number) {
      for (const channel of channelsByParent.get(parentId) ?? []) {
        if (channel.temporary || channel.id === editing?.id) continue;
        let label = channel.name;
        for (let number = 2; labels.has(label); number++) label = $_("audio.devices.duplicate", { label: channel.name, number });
        labels.add(label);
        options.push({ id: channel.id, label, value: `channel:${channel.id}`, depth });
        appendChildren(channel.id, depth + 1);
      }
    }

    appendChildren(null, 0);
    return options;
  });
  const selectedParent = $derived(parentOptions.find(({ id }) => id === parentChannelId)?.value ?? "");

  function selectParent(value: string) {
    const parent = parentOptions.find((option) => option.value === value);
    if (parent) parentChannelId = parent.id;
  }

  async function saveChannel(event: SubmitEvent) {
    event.preventDefault();
    if (!online || channelFormOrigin !== workspace.serverOrigin) {
      workspace.actionError = $_("channelForm.reconnect");
      return;
    }
    const payload: Record<string, unknown> = { name: newChannelName.trim(), description: channelDescription };
    if (editing) payload.channelId = editing.id;
    else if (workspace.voiceE2ee) payload.e2ee = e2ee;
    if (canSetAudioBitrate && channelAudioBitrate !== (editing?.audioBitrate ?? null)) payload.audioBitrate = channelAudioBitrate;
    if (workspace.channelBackgrounds) payload.backgroundImageUrl = backgroundImageUrl.trim() || null;
    if (workspace.channelIcons) payload.icon = channelIcon.trim() || null;
    if (workspace.talkPower && (neededTalkPower ?? 0) !== (editing?.neededTalkPower ?? 0)) payload.neededTalkPower = neededTalkPower ?? 0;
    if (canSetChannelAccess) {
      if (parentChannelId !== (editing?.parentId ?? "")) payload.parentId = parentChannelId || null;
      if (channelCapacity !== (editing?.capacity ?? undefined)) payload.capacity = channelCapacity ?? null;
      if (removeChannelPassword) payload.password = null;
      else if (newChannelPassword) payload.password = newChannelPassword;
    }
    if (!await workspace.run("channel-save", "save_channel", { payload })) return;
    newChannelPassword = "";
    if (rolePermissions?.changes().length && !await workspace.runAction("channel-permissions", () => rolePermissions!.save())) return;
    onsaved();
  }
</script>

<form class="dialog-form" bind:this={channelForm} onsubmit={saveChannel}>
  {#if editing?.canManagePermissions}
    <div class="admin-tabs" aria-label={$_("channelForm.sections")}>
      <Button type="button" variant="outline" aria-pressed={tab === "overview"} onclick={() => (tab = "overview")}>{$_("channelForm.overview")}</Button>
      <Button type="button" variant="outline" aria-pressed={tab === "roles"} onclick={() => (tab = "roles")}>{$_("channelForm.roles")}</Button>
    </div>
  {/if}
  {#if actionError}<p class="form-error" role="alert">{actionError}</p>{/if}
  {#if tab === "overview"}
    <label>{$_("channelForm.name")}<Input required maxlength={80} bind:value={newChannelName} /></label>
    <label>{$_("channelForm.description")}<Textarea rows={2} maxlength={1000} bind:value={channelDescription} /></label>
    {#if editing}
      <div class="text-sm">
        <p>{$_("channelForm.e2ee")}</p>
        <p class="field-hint">{$_(editing.e2ee ? "channelForm.e2eeEnabled" : "channelForm.e2eeDisabled")} {$_("channelForm.e2eeFixed")}</p>
      </div>
    {:else if workspace.voiceE2ee}
      <div class="grid gap-1">
        <label for={encryptionId} class="flex items-center gap-2">
          <Switch.Root id={encryptionId} type="button" bind:checked={e2ee} aria-describedby={encryptionId + "-hint"}
            class="inline-flex h-5 w-9 shrink-0 items-center rounded-full bg-input p-0.5 focus-visible:ring-2 focus-visible:ring-ring data-[state=checked]:bg-primary">
            <Switch.Thumb class="block size-4 rounded-full bg-background transition-transform data-[state=checked]:translate-x-4" />
          </Switch.Root>
          {$_("channelForm.e2ee")}
        </label>
        <p id={encryptionId + "-hint"} class="field-hint">{$_("channelForm.e2eeHint")}</p>
      </div>
    {/if}
    {#if canSetChannelAccess}
      {#if channelForm}
        <BitsConfig defaultPortalTo={channelForm}>
          <SelectField label={$_("channelForm.parent")} options={parentOptions} placeholder={$_("channelForm.parentUnavailable")}
            bind:value={() => selectedParent, selectParent} />
        </BitsConfig>
      {/if}
      <label>{$_("channelForm.capacity")}<Input type="number" min="1" max="1024" placeholder={$_("channelForm.serverDefault")} bind:value={channelCapacity} /></label>
      <label>{editing?.passwordRequired ? $_("channelForm.newPassword") : $_("channelForm.password")}
        <Input type="password" autocomplete="new-password" maxlength={128} disabled={removeChannelPassword} bind:value={newChannelPassword}
          placeholder={editing?.passwordRequired ? $_("channelForm.keepPassword") : $_("common.optional")} />
      </label>
      {#if editing?.passwordRequired}
        <Checkbox label={$_("channelForm.removePassword")} bind:checked={removeChannelPassword} />
      {/if}
    {/if}
    {#if workspace.talkPower}
      <label>{$_("channelForm.neededTalkPower")}<Input type="number" min="0" max="1000" step="1" placeholder="0" bind:value={neededTalkPower} /></label>
      <p class="field-hint">{$_("channelForm.neededTalkPowerHint")}</p>
    {/if}
    {#if canSetAudioBitrate && channelForm}
      <BitsConfig defaultPortalTo={channelForm}>
        <VoiceBitrateField label={$_("channelForm.bitrate")} defaultLabel={$_("channelForm.serverDefault")}
          defaultBitrate={snapshot?.targetAudioBitrate} savedBitrate={editing?.audioBitrate} bind:value={channelAudioBitrate} />
      </BitsConfig>
    {/if}
    {#if workspace.channelIcons}
      <div class="grid min-w-0 gap-1">
        <span class="text-sm font-medium">{$_("channelForm.emoji")}</span>
        <div class="flex items-center gap-2">
          {#if channelForm}
            <BitsConfig defaultPortalTo={channelForm}>
              <EmojiPicker bind:open={iconPickerOpen} side="bottom" align="start"
                label={channelIcon ? $_("channelForm.emojiCurrent", { emoji: channelIcon }) : $_("channelForm.chooseEmoji")}
                triggerClass={buttonVariants({ variant: "outline", class: "justify-start gap-2" })}
                onpick={(emoji) => { channelIcon = emoji; iconPickerOpen = false; }}>
                {#if channelIcon}
                  <span class="text-lg leading-none">{channelIcon}</span><span>{$_("channelForm.change")}</span>
                {:else}
                  <Smile size={17} /><span>{$_("emoji.choose")}</span>
                {/if}
              </EmojiPicker>
            </BitsConfig>
          {/if}
          {#if channelIcon}
            <Button type="button" variant="ghost" onclick={() => (channelIcon = "")}><X size={17} />{$_("settings.appearance.remove")}</Button>
          {/if}
        </div>
      </div>
    {/if}
    {#if workspace.channelBackgrounds}
      <label>{$_("channelForm.background")} <Input type="url" pattern="https://.+" maxlength={512} placeholder="https://example.com/channel.jpg"
        autocomplete="off" spellcheck="false" title={$_("channelForm.backgroundHttps")} bind:value={backgroundImageUrl} /></label>
      {#if editing}<p class="field-hint">{$_("channelForm.backgroundClear")}</p>{/if}
    {/if}
  {/if}
  {#if editing?.canManagePermissions}
    <!-- Kept mounted while hidden so unsaved role changes survive switching tabs. -->
    <div class="grid min-w-0" style:display={tab === "roles" ? null : "none"}>
      <ChannelPermissions origin={channelFormOrigin} channelId={editing.id} disabled={Boolean(pending)}
        bind:this={rolePermissions} />
    </div>
  {/if}
  <Button variant="default" type="submit" disabled={Boolean(pending)}>{editing ? $_("common.saveChanges") : $_("channelForm.create")}</Button>
</form>
