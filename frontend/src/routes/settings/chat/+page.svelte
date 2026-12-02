<script lang="ts">
  import { MessageCircle } from "@lucide/svelte";
  import ChatMessage from "#lib/components/chat/ChatMessage.svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { defaultChatDisplay, getChatDisplay, type ChatDisplay } from "#lib/chat/chat-display";
  import { _ } from "#lib/i18n";

  const display = getChatDisplay();
  const densities = $derived([
    { value: "comfortable", label: $_("settings.chat.comfortable") },
    { value: "compact", label: $_("settings.chat.compact") },
  ] as const);
  const sample = $derived([
    { id: 1, senderId: "moana", name: "Moana", createdAt: new Date(2026, 0, 1, 10, 42).getTime(), text: $_("settings.chat.sampleOne") },
    { id: 2, senderId: "moana", name: "Moana", createdAt: new Date(2026, 0, 1, 10, 43).getTime(), text: $_("settings.chat.sampleTwo") },
    { id: 3, senderId: "ari", name: "Ari", createdAt: new Date(2026, 0, 1, 10, 44).getTime(), text: $_("settings.chat.sampleThree") },
  ]);
  const isDefault = $derived(
    display.value.density === defaultChatDisplay.density &&
    display.value.showAvatars === defaultChatDisplay.showAvatars &&
    display.value.showTimestamps === defaultChatDisplay.showTimestamps &&
    display.value.groupMessages === defaultChatDisplay.groupMessages &&
    display.value.previewMedia === defaultChatDisplay.previewMedia,
  );
  let saveFailed = $state(false);

  function update(changes: Partial<ChatDisplay>) {
    saveFailed = !display.update({ ...display.value, ...changes });
  }
</script>

<svelte:head><title>{$_("settings.chat.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header">
    <div class="heading-icon"><MessageCircle size={19} aria-hidden="true" /></div>
    <h1>{$_("settings.chat.title")}</h1>
  </header>
  <div class="workspace settings-content">
    <section class="settings-card" aria-labelledby="display-heading">
      <div class="settings-row">
        <div class="settings-heading">
          <h2 id="display-heading">{$_("settings.chat.displayHeading")}</h2>
          <p class="field-hint">{$_("settings.chat.displayHint")}</p>
        </div>
        <Button variant="outline" disabled={isDefault && !saveFailed} onclick={() => update({ ...defaultChatDisplay, sendTypingIndicators: display.value.sendTypingIndicators })}>{$_("settings.chat.reset")}</Button>
      </div>
      <div class="display-layout">
        <div class="display-controls">
          <SelectField label={$_("settings.chat.density")} options={densities}
            bind:value={() => display.value.density, (density) => update({ density })} />
          <div>
            <Checkbox label={$_("settings.chat.showAvatars")} bind:checked={() => display.value.showAvatars, (showAvatars) => update({ showAvatars })} />
            <Checkbox label={$_("settings.chat.showTimestamps")} bind:checked={() => display.value.showTimestamps, (showTimestamps) => update({ showTimestamps })} />
            <Checkbox label={$_("settings.chat.groupMessages")} bind:checked={() => display.value.groupMessages, (groupMessages) => update({ groupMessages })} />
            <p class="field-hint">{$_("settings.chat.groupHint")}</p>
          </div>
          <div>
            <Checkbox label={$_("settings.chat.previewMedia")} bind:checked={() => display.value.previewMedia, (previewMedia) => update({ previewMedia })} />
            <p class="field-hint">{$_("settings.chat.previewMediaHint")}</p>
          </div>
        </div>
        <div class="display-preview">
          <h3 id="chat-preview-heading">{$_("settings.chat.preview")}</h3>
          <div class="chat-preview" role="group" aria-labelledby="chat-preview-heading">
            {#each sample as message, index (message.id)}
              <ChatMessage {message} previous={sample[index - 1]} name={message.name} showProfilePicture={false}>
                <p>{message.text}</p>
              </ChatMessage>
            {/each}
          </div>
        </div>
      </div>
    </section>
    <section class="settings-card" aria-labelledby="chat-privacy-heading">
      <div class="settings-heading">
        <h2 id="chat-privacy-heading">{$_("settings.chat.privacyHeading")}</h2>
      </div>
      <div>
        <Checkbox label={$_("settings.chat.sendTypingIndicators")}
          bind:checked={() => display.value.sendTypingIndicators, (sendTypingIndicators) => update({ sendTypingIndicators })} />
        <p class="field-hint">{$_("settings.chat.sendTypingIndicatorsHint")}</p>
      </div>
    </section>
    {#if saveFailed}
      <p class="form-error" role="alert">{$_("settings.chat.saveError")}</p>
    {/if}
  </div>
</main>

<style>
  .display-layout { display: grid; gap: var(--settings-padding); align-items: start; }
  .display-controls { display: grid; gap: .65rem; }
  .display-preview h3 { font-size: var(--type-small); }
  .chat-preview {
    margin-block-start: .4rem;
    padding-block: .3rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--background);
  }
  @container settings-pane (min-width: 44rem) {
    .display-layout { grid-template-columns: minmax(0, 2fr) minmax(0, 3fr); }
  }
</style>
