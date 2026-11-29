<script lang="ts">
  import { _ } from "#lib/i18n";
  import Avatar from "#lib/components/Avatar.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Upload } from "@lucide/svelte";
  import { onDestroy } from "svelte";
  import Cropper from "cropperjs";
  import { Button } from "#lib/components/ui/button/index.js";
  import { messageFrom, type Account } from "#lib/connection/client";
  import { encodeProfilePictureCanvas, maxProfilePictureBytes, updateProfilePicture } from "#lib/identity/profile-picture";
  import { getWorkspace } from "#lib/workspace";

  let { account }: { account: Account } = $props();
  const workspace = getWorkspace();
  let saving = $state(false);
  let status = $state("");
  let error = $state("");
  const disabled = $derived(saving || Boolean(workspace.pending) || workspace.view.phase !== "online");

  // The cropper is rendered inside a modal. `source` is the object URL of the chosen image and doubles
  // as the modal's open flag; the Cropper instance and object URL are torn down as soon as it closes.
  let source = $state<string | null>(null);
  let imageElement = $state<HTMLImageElement>();
  let cropReady = $state(false);
  let cropper: Cropper | null = null;
  let objectUrl: string | null = null;

  async function save(data: string | null) {
    const origin = workspace.serverOrigin;
    const connectionId = workspace.view.snapshot?.connectionId;
    if (disabled || !origin || !connectionId) return;
    saving = true;
    status = "";
    error = "";
    try {
      if (workspace.serverOrigin !== origin || workspace.view.snapshot?.connectionId !== connectionId) return;
      const avatarId = await updateProfilePicture(origin, data);
      workspace.cacheProfilePicture(origin, account.id, avatarId, data);
      status = data ? $_("profilePicture.updated") : $_("profilePicture.removed");
    } catch (cause) {
      error = messageFrom(cause);
    } finally {
      saving = false;
    }
  }

  function choosePicture(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file) return;
    if (file.size > maxProfilePictureBytes) {
      error = $_("settings.appearance.imageTooLarge");
      return;
    }
    status = "";
    error = "";
    teardownCropper();
    objectUrl = URL.createObjectURL(file);
    source = objectUrl;
  }

  // A square canvas with the selection pinned over all of it: dragging pans the image and the wheel
  // or a pinch zooms it. `max-inset="0"` rejects any transform that would leave part of the selection
  // uncovered, so the crop is always filled by the picture.
  const cropTemplate = `<cropper-canvas background>
    <cropper-image initial-fit="cover" min-fit="cover" max-inset="0" translatable scalable></cropper-image>
    <cropper-selection initial-coverage="1" aspect-ratio="1" outlined>
      <cropper-grid role="grid" covered></cropper-grid>
      <cropper-handle action="move" plain></cropper-handle>
    </cropper-selection>
  </cropper-canvas>`;

  function initCropper() {
    const image = imageElement;
    if (!image || cropper) return;
    const instance = new Cropper(image, { template: cropTemplate });
    cropper = instance;
    instance.getCropperImage()?.$ready().then(() => {
      if (cropper === instance) cropReady = true;
    }, () => {
      if (cropper === instance) handleImageError();
    });
  }

  function teardownCropper() {
    cropper?.destroy();
    cropper = null;
    if (objectUrl) {
      URL.revokeObjectURL(objectUrl);
      objectUrl = null;
    }
  }

  function closeCropper() {
    teardownCropper();
    cropReady = false;
    source = null;
  }

  function handleImageError() {
    error = $_("settings.appearance.imageUnreadable");
    closeCropper();
  }

  async function confirmCrop() {
    const selection = cropReady ? cropper?.getCropperSelection() : null;
    if (!selection) return;
    let canvas: HTMLCanvasElement;
    try {
      canvas = await selection.$toCanvas({ width: 1024, height: 1024 });
    } catch {
      closeCropper();
      error = $_("errors.imagePrepare");
      return;
    }
    closeCropper();
    try {
      void save(encodeProfilePictureCanvas(canvas));
    } catch (cause) {
      error = messageFrom(cause);
    }
  }

  onDestroy(teardownCropper);
</script>

<section class="settings-card" aria-labelledby="profile-picture-heading">
  <div class="settings-row">
    <div class="picture-heading">
      <Avatar name={account.displayName} accountId={account.id} />
      <div class="settings-heading">
        <h2 id="profile-picture-heading">{$_("profilePicture.title")}</h2>
        <p class="field-hint" id="profile-picture-hint">{$_("profilePicture.hint")}</p>
      </div>
    </div>
    <div class="picture-actions">
      <label class="file-control">
        <Upload size={16} aria-hidden="true" /> {account.avatarId ? $_("profilePicture.replace") : $_("profilePicture.upload")}
        <input type="file" accept="image/png,image/jpeg,image/webp" aria-describedby="profile-picture-hint" {disabled} onchange={choosePicture} />
      </label>
      {#if account.avatarId}
        <Button variant="outline" {disabled} onclick={() => save(null)}>{$_("profilePicture.remove")}</Button>
      {/if}
    </div>
  </div>
  {#if saving || status}<p class="form-status" role="status">{saving ? $_("profilePicture.saving") : status}</p>{/if}
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
</section>

<Modal class="profile-crop" bind:open={() => source !== null, (open) => { if (!open) closeCropper(); }}
  title={$_("profilePicture.cropTitle")} description={$_("profilePicture.cropDescription")}>
  <div class="crop-stage">
    {#if source}
      <img bind:this={imageElement} src={source} alt="" onload={initCropper} onerror={handleImageError} />
    {/if}
  </div>
  <div class="dialog-actions">
    <Button type="button" variant="outline" onclick={closeCropper}>{$_("common.cancel")}</Button>
    <Button type="button" disabled={!cropReady} onclick={confirmCrop}>{$_("common.save")}</Button>
  </div>
</Modal>

<style>
  .picture-heading { display: flex; flex: 1 1 16rem; align-items: center; min-width: 0; gap: .75rem; }
  .picture-actions { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
  .file-control {
    gap: .375rem;
    padding: .25rem .625rem;
    border-color: var(--input);
    border-radius: var(--radius-lg);
    background: var(--background);
    font-size: var(--type-small);
  }
  .crop-stage { margin-bottom: 16px; }
  .crop-stage :global(cropper-canvas) {
    width: 100%;
    height: auto;
    aspect-ratio: 1;
    border-radius: var(--radius-lg);
    overflow: hidden;
    background: var(--muted);
  }
  :global(.app-dialog.profile-crop) { width: min(34rem, calc(100vw - 24px)); }
</style>
