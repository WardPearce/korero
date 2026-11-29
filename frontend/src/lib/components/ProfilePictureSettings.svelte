<script lang="ts">
  import Avatar from "#lib/components/Avatar.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Upload } from "@lucide/svelte";
  import { onDestroy } from "svelte";
  import Cropper from "cropperjs";
  import "cropperjs/dist/cropper.css";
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
      status = data ? "Profile picture updated." : "Profile picture removed.";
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
      error = "Choose an image smaller than 10 MiB.";
      return;
    }
    status = "";
    error = "";
    teardownCropper();
    objectUrl = URL.createObjectURL(file);
    source = objectUrl;
  }

  function initCropper() {
    const image = imageElement;
    if (!image || cropper) return;
    cropper = new Cropper(image, {
      aspectRatio: 1,
      viewMode: 1,
      dragMode: "move",
      autoCropArea: 1,
      movable: true,
      zoomable: true,
      scalable: true,
      rotatable: true,
      zoomOnWheel: true,
      responsive: true,
      ready: () => { cropReady = true; },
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
    error = "Choose a readable PNG, JPEG, or WebP image.";
    closeCropper();
  }

  function confirmCrop() {
    if (!cropper || !cropReady) return;
    const canvas = cropper.getCroppedCanvas({
      maxWidth: 1024,
      maxHeight: 1024,
      imageSmoothingEnabled: true,
      imageSmoothingQuality: "high",
    });
    if (!canvas) {
      closeCropper();
      error = "This device could not prepare the image.";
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
        <h2 id="profile-picture-heading">Profile picture</h2>
        <p class="field-hint" id="profile-picture-hint">PNG, JPEG, or WebP up to 10 MiB. Drag and zoom to crop a square.</p>
      </div>
    </div>
    <div class="picture-actions">
      <label class="file-control">
        <Upload size={16} aria-hidden="true" /> {account.avatarId ? "Replace picture" : "Upload picture"}
        <input type="file" accept="image/png,image/jpeg,image/webp" aria-describedby="profile-picture-hint" {disabled} onchange={choosePicture} />
      </label>
      {#if account.avatarId}
        <Button variant="outline" {disabled} onclick={() => save(null)}>Remove picture</Button>
      {/if}
    </div>
  </div>
  {#if saving || status}<p class="form-status" role="status">{saving ? "Saving profile picture…" : status}</p>{/if}
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
</section>

<Modal class="profile-crop" bind:open={() => source !== null, (open) => { if (!open) closeCropper(); }}
  title="Crop profile picture" description="Drag to move, use the wheel or pinch to zoom, and resize the square to choose what appears.">
  <div class="crop-stage">
    {#if source}
      <img bind:this={imageElement} src={source} alt="" onload={initCropper} onerror={handleImageError} />
    {/if}
  </div>
  <div class="dialog-actions">
    <Button type="button" variant="outline" onclick={closeCropper}>Cancel</Button>
    <Button type="button" disabled={!cropReady} onclick={confirmCrop}>Save</Button>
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
  .crop-stage :global(.cropper-container) {
    display: block;
    max-width: 100%;
    margin: 0 auto;
    border-radius: var(--radius-lg);
    overflow: hidden;
    background: var(--muted);
  }
  :global(.app-dialog.profile-crop) { width: min(34rem, calc(100vw - 24px)); }
</style>
