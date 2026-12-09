<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _, locale } from "#lib/i18n";
  import type { CustomEmoji, CustomEmojiKind } from "korero-chat/source";
  import { ImagePlus, Pencil, Trash, X } from "@lucide/svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import Modal from "#lib/components/Modal.svelte";
  import CustomEmojiImage from "#lib/components/chat/CustomEmojiImage.svelte";
  import { apiFor, messageFrom, requestError } from "#lib/connection/client";
  import { formatBytes } from "#lib/metrics-format";
  import { getWorkspace } from "#lib/workspace";

  let { origin }: { origin: string } = $props();

  const workspace = getWorkspace();
  const namePattern = /^[a-z0-9_]{2,32}$/;
  const imageTypes = ["image/png", "image/gif", "image/webp"];
  const uid = $props.id();

  let kind = $state<CustomEmojiKind>("emoji");
  let name = $state("");
  /** The name last suggested from a file name, so typing over it is never undone. */
  let suggestedName = "";
  let file = $state.raw<File | null>(null);
  let size = $state.raw<{ width: number; height: number } | null>(null);
  let fileInput = $state<HTMLInputElement>();
  let dragging = $state(false);
  let uploading = $state(false);
  let error = $state("");
  let view = $state<CustomEmojiKind>("emoji");
  let renaming = $state<{ id: string; name: string } | null>(null);
  let deleting = $state<CustomEmoji | null>(null);

  const limits = $derived(workspace.customEmojiLimits);
  const catalog = $derived(workspace.customEmojis);
  const counts = $derived({
    emoji: catalog.filter((item) => item.kind === "emoji").length,
    sticker: catalog.filter((item) => item.kind === "sticker").length,
  });
  const items = $derived(catalog.filter((item) => item.kind === view).toSorted((first, second) => first.name.localeCompare(second.name)));
  const used = $derived(catalog.reduce((total, item) => total + item.size, 0));
  const maxBytes = $derived(kind === "sticker" ? limits?.stickerBytes : limits?.emojiBytes);
  const maxSide = $derived(kind === "sticker" ? limits?.stickerSide ?? 320 : limits?.emojiSide ?? 128);
  const nameValid = $derived(namePattern.test(name));
  const preview = $derived(file ? URL.createObjectURL(file) : "");
  const fileProblem = $derived.by(() => {
    if (!file) return "";
    if (!imageTypes.includes(file.type)) return $_("admin.emojis.typeInvalid");
    if (maxBytes !== undefined && file.size > maxBytes) return $_("admin.emojis.tooLarge", { size: formatBytes(maxBytes) });
    if (size && (size.width > maxSide || size.height > maxSide)) {
      return $_("admin.emojis.tooWide", { width: size.width, height: size.height, side: maxSide });
    }
    return "";
  });
  const ready = $derived(!!file && nameValid && !fileProblem && !uploading);

  $effect(() => {
    const url = preview;
    return () => { if (url) URL.revokeObjectURL(url); };
  });

  function suggestName(source: File) {
    if (name && name !== suggestedName) return;
    const base = source.name.replace(/\.[^.]*$/, "").toLowerCase().replace(/[^a-z0-9_]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 32);
    suggestedName = base.length >= 2 ? base : "";
    name = suggestedName;
  }

  function choose(source: File | null | undefined) {
    error = "";
    size = null;
    file = source ?? null;
    if (source) suggestName(source);
  }

  function clearFile() {
    choose(null);
    if (fileInput) fileInput.value = "";
  }

  function drop(event: DragEvent) {
    event.preventDefault();
    dragging = false;
    if (uploading) return;
    const source = event.dataTransfer?.files[0];
    if (source) choose(source);
  }

  function encode(source: File) {
    return new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ""));
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(source);
    });
  }

  function uploader(accountId: string | null) {
    if (!accountId) return "";
    const snapshot = workspace.view.snapshot;
    if (snapshot?.account.id === accountId) return snapshot.account.displayName;
    return snapshot?.presence.find((entry) => entry.accountId === accountId)?.displayName ?? "";
  }

  function details(item: CustomEmoji) {
    const parts = [formatBytes(item.size), `${item.width}×${item.height}`];
    if (item.animated) parts.push($_("admin.emojis.animated"));
    const by = uploader(item.createdBy);
    if (by) parts.push($_("admin.emojis.uploadedBy", { name: by }));
    return parts.join(" · ");
  }

  async function upload(event: SubmitEvent) {
    event.preventDefault();
    if (uploading || !file) return;
    if (!nameValid) {
      error = $_("admin.emojis.nameInvalid");
      return;
    }
    if (fileProblem) return;
    error = "";
    uploading = true;
    try {
      const uploaded = kind;
      const result = await apiFor(origin).emojis.post({ kind, name, data: await encode(file) });
      if (result.error || !result.data) throw requestError(result.error);
      name = "";
      suggestedName = "";
      clearFile();
      view = uploaded;
    } catch (cause) {
      error = messageFrom(cause);
    } finally {
      uploading = false;
    }
  }

  async function saveRename(event: SubmitEvent) {
    event.preventDefault();
    const target = renaming;
    if (!target) return;
    if (!namePattern.test(target.name)) {
      error = $_("admin.emojis.nameInvalid");
      return;
    }
    error = "";
    if (await workspace.run("emoji-rename", "rename_emoji", { id: target.id, name: target.name })) renaming = null;
  }

  async function confirmDelete() {
    const target = deleting;
    if (!target) return;
    if (await workspace.run("emoji-delete", "delete_emoji", { id: target.id })) deleting = null;
  }
</script>

<section class="emoji-manager" aria-labelledby="{uid}-heading">
  <header class="heading">
    <div>
      <h3 id="{uid}-heading">{$_("admin.tabs.emojis")}</h3>
      <p class="field-hint">{$_("admin.emojis.hint", { emojiSide: limits?.emojiSide ?? 128, stickerSide: limits?.stickerSide ?? 320 })}</p>
    </div>
    {#if limits}
      <div class="usage" role="group" aria-label={$_("admin.emojis.usage")}>
        <label>
          <span>{$_("admin.emojis.storage", { used: formatBytes(used), limit: formatBytes(limits.storageBytes) })}</span>
          <progress max={limits.storageBytes} value={used}></progress>
        </label>
        <label>
          <span>{$_("admin.emojis.count", { used: catalog.length.toLocaleString($locale), limit: limits.count.toLocaleString($locale) })}</span>
          <progress max={limits.count} value={catalog.length}></progress>
        </label>
      </div>
    {/if}
  </header>

  <form class="composer" onsubmit={upload} aria-labelledby="{uid}-new">
    <h4 id="{uid}-new" class="sr-only">{$_("admin.emojis.addNew")}</h4>
    <label class={["drop", kind, { dragging, filled: !!file, invalid: !!fileProblem }]}
      ondragenter={(event) => { event.preventDefault(); dragging = true; }}
      ondragover={(event) => { event.preventDefault(); }}
      ondragleave={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) dragging = false; }}
      ondrop={drop}>
      <input bind:this={fileInput} class="sr-only" type="file" accept={imageTypes.join(",")} disabled={uploading}
        aria-label={$_("admin.emojis.image")} aria-describedby="{uid}-limits"
        onchange={(event) => choose(event.currentTarget.files?.[0])} />
      {#if preview}
        <img src={preview} alt="" onload={(event) => { const image = event.currentTarget as HTMLImageElement; size = { width: image.naturalWidth, height: image.naturalHeight }; }} />
      {:else}
        <ImagePlus aria-hidden="true" />
        <span class="drop-text">{dragging ? $_("admin.emojis.dropActive") : $_("admin.emojis.dropHint")}</span>
      {/if}
    </label>

    <div class="fields">
      <div class="kind" role="radiogroup" aria-label={$_("admin.emojis.kind")}>
        {#each [["emoji", $_("admin.emojis.kindEmoji")], ["sticker", $_("admin.emojis.kindSticker")]] as const as [value, label] (value)}
          <label class={{ selected: kind === value }}>
            <input class="sr-only" type="radio" name="{uid}-kind" {value} bind:group={kind} disabled={uploading} />
            {label}
          </label>
        {/each}
      </div>

      <div class="field">
        <label for="{uid}-name">{$_("admin.emojis.name")}</label>
        <div class={["name", { colons: kind === "emoji" }]}>
          <Input id="{uid}-name" bind:value={name} maxlength={32} autocomplete="off" spellcheck="false" placeholder="party_parrot"
            disabled={uploading} aria-invalid={name !== "" && !nameValid} aria-describedby="{uid}-name-hint"
            oninput={() => { name = name.toLowerCase(); }} />
        </div>
        <p id="{uid}-name-hint" class={["field-hint", { "form-error": name !== "" && !nameValid }]}>{$_("admin.emojis.nameInvalid")}</p>
      </div>

      {#if file}
        <div class="file">
          <span class="truncate">{file.name}</span>
          <span class="field-hint">{formatBytes(file.size)}{#if size}{" · "}{size.width}×{size.height}{/if}</span>
          <Button type="button" size="icon-xs" variant="ghost" aria-label={$_("admin.emojis.removeImage")} disabled={uploading} onclick={clearFile}>
            <X />
          </Button>
        </div>
      {/if}
      <p id="{uid}-limits" class="field-hint">{$_("admin.emojis.limits", { size: maxBytes === undefined ? "—" : formatBytes(maxBytes), side: maxSide })}</p>
      {#if fileProblem || error}<p class="form-error" role="alert">{fileProblem || error}</p>{/if}

      <div class="submit">
        <Button type="submit" disabled={!ready}>{uploading ? $_("admin.emojis.uploading") : $_("admin.emojis.upload")}</Button>
      </div>
    </div>
  </form>

  <div class="library">
    <div class="tabs" role="tablist" aria-label={$_("admin.emojis.library")}>
      {#each [["emoji", $_("admin.emojis.emojis")], ["sticker", $_("chat.stickers")]] as const as [value, label] (value)}
        <button type="button" role="tab" id="{uid}-tab-{value}" aria-controls="{uid}-panel" aria-selected={view === value}
          tabindex={view === value ? 0 : -1} onclick={() => { view = value; renaming = null; }}
          onkeydown={(event) => {
            if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
            view = view === "emoji" ? "sticker" : "emoji";
            document.getElementById(`${uid}-tab-${view}`)?.focus();
          }}>
          {label}<span class="count">{counts[value].toLocaleString($locale)}</span>
        </button>
      {/each}
    </div>

    <div id="{uid}-panel" role="tabpanel" aria-labelledby="{uid}-tab-{view}">
      {#if items.length}
        <ul class={["grid", view]}>
          {#each items as item (item.id)}
            <li class="tile">
              <Tooltip text={details(item)}>{#snippet child({ props })}
                <span {...props} class="preview"><CustomEmojiImage id={item.id} alt={item.name} /></span>
              {/snippet}</Tooltip>
              {#if renaming?.id === item.id}
                <form class="rename" onsubmit={saveRename}>
                  <Input bind:value={renaming.name} aria-label={$_("admin.emojis.newName", { name: item.name })} required minlength={2} maxlength={32}
                    autocomplete="off" spellcheck="false" />
                  <div class="rename-actions">
                    <Button type="submit" size="xs">{$_("common.save")}</Button>
                    <Button type="button" size="xs" variant="ghost" onclick={() => { renaming = null; }}>{$_("common.cancel")}</Button>
                  </div>
                </form>
              {:else}
                <strong class="truncate">{item.name}</strong>
                <span class="field-hint truncate">{formatBytes(item.size)}{#if item.animated}{" · "}{$_("admin.emojis.animated")}{/if}</span>
                <div class="actions">
                  <Button size="icon-xs" variant="secondary" aria-label={$_("admin.emojis.rename", { name: item.name })}
                    onclick={() => { error = ""; renaming = { id: item.id, name: item.name }; }}><Pencil /></Button>
                  <Button size="icon-xs" variant="destructive" aria-label={$_("admin.emojis.delete", { name: item.name })}
                    onclick={() => { deleting = item; }}><Trash /></Button>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="empty field-hint">{view === "sticker" ? $_("admin.emojis.noStickers") : $_("admin.emojis.noEmojis")}</p>
      {/if}
    </div>
  </div>
</section>

<Modal bind:open={() => deleting !== null, (open) => { if (!open) deleting = null; }}
  title={$_("admin.emojis.deleteTitle", { name: deleting?.name ?? "" })} description={$_("admin.emojis.deleteDescription")}>
  <div class="dialog-actions">
    <Button variant="outline" onclick={() => { deleting = null; }}>{$_("common.cancel")}</Button>
    <Button variant="destructive" onclick={confirmDelete}>{$_("common.delete")}</Button>
  </div>
</Modal>

<style>
  .emoji-manager { display: grid; gap: 1rem; }
  .heading { display: grid; gap: .75rem; }
  .heading h3 { margin: 0 0 .2rem; }
  .heading p { margin: 0; }
  .usage { display: grid; gap: .5rem 1rem; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); }
  .usage label { display: grid; gap: .3rem; color: var(--muted-foreground); font-size: var(--type-small); }
  .usage progress { width: 100%; height: 4px; accent-color: var(--primary); }

  .composer { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 1rem; padding: 1rem;
    border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--card); }
  .drop { display: grid; place-content: center; justify-items: center; gap: .4rem; align-self: start; width: 9rem; aspect-ratio: 1;
    padding: .75rem; border: 1.5px dashed var(--border); border-radius: var(--radius-md); color: var(--muted-foreground);
    text-align: center; font-size: var(--type-small); cursor: pointer; transition: border-color .15s, background-color .15s;
    background-color: var(--muted);
    /* A checkerboard so transparent edges are visible against the preview. */
    background-image: conic-gradient(from 90deg, transparent 25%, color-mix(in oklab, var(--foreground) 6%, transparent) 0 50%, transparent 0 75%, color-mix(in oklab, var(--foreground) 6%, transparent) 0);
    background-size: 16px 16px; }
  .drop:not(.filled) { background-image: none; }
  .drop:hover, .drop.dragging { border-color: var(--primary); background-color: color-mix(in oklab, var(--primary) 8%, var(--muted)); }
  .drop:has(input:focus-visible) { outline: 2px solid var(--ring); outline-offset: 2px; }
  .drop.filled { border-style: solid; }
  .drop.invalid { border-color: var(--destructive); }
  .drop :global(svg) { width: 1.75rem; height: 1.75rem; }
  .drop img { max-width: 100%; max-height: 100%; object-fit: contain; image-rendering: auto; }
  .drop.emoji img { width: 4rem; height: 4rem; }
  .drop.sticker img { width: 7.5rem; height: 7.5rem; }
  .drop-text { max-width: 7rem; line-height: 1.3; }

  .fields { display: grid; align-content: start; gap: .6rem; min-width: 0; }
  .fields p { margin: 0; }
  .field { display: grid; gap: .3rem; }
  .field > label { font-size: var(--type-small); font-weight: 500; }
  .kind { display: inline-grid; grid-auto-flow: column; justify-self: start; padding: 3px; gap: 2px;
    border-radius: var(--radius-md); background: var(--muted); }
  .kind label { padding: .25rem .9rem; border-radius: calc(var(--radius-md) - 2px); color: var(--muted-foreground);
    font-size: var(--type-small); font-weight: 500; cursor: pointer; transition: background-color .15s, color .15s; }
  .kind label:hover { color: var(--foreground); }
  .kind label.selected { background: var(--background); color: var(--foreground); box-shadow: var(--shadow-raised); }
  .kind label:has(input:focus-visible) { outline: 2px solid var(--ring); outline-offset: 1px; }
  .name { position: relative; }
  .name.colons::before, .name.colons::after { content: ":"; position: absolute; top: 50%; translate: 0 -52%;
    color: var(--muted-foreground); pointer-events: none; }
  .name.colons::before { left: .6rem; }
  .name.colons::after { right: .6rem; }
  .name.colons :global(input) { padding-inline: 1.15rem; }
  .file { display: flex; align-items: center; gap: .5rem; min-width: 0; font-size: var(--type-small); }
  .file .truncate { min-width: 0; }
  .file .field-hint { flex: none; }
  .submit { display: flex; justify-content: flex-end; }

  .library { display: grid; gap: .75rem; }
  .tabs { display: flex; gap: 1rem; border-bottom: 1px solid var(--border); }
  .tabs button { display: inline-flex; align-items: center; gap: .4rem; margin-bottom: -1px; padding: .4rem .1rem;
    border-bottom: 2px solid transparent; color: var(--muted-foreground); font-weight: 600; }
  .tabs button:hover { color: var(--foreground); }
  .tabs button[aria-selected="true"] { border-color: var(--primary); color: var(--foreground); }
  .count { padding: 0 .4rem; border-radius: 999px; background: var(--muted); font-size: var(--type-caption); font-weight: 500; }
  .grid { display: grid; gap: .5rem; grid-template-columns: repeat(auto-fill, minmax(7.5rem, 1fr)); }
  .grid.sticker { grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr)); }
  .tile { position: relative; display: grid; justify-items: center; gap: .2rem; min-width: 0; padding: .75rem .5rem .6rem;
    border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--card); text-align: center; }
  .tile:hover, .tile:focus-within { background: var(--control-hover); }
  .tile strong { max-width: 100%; font-size: var(--type-small); }
  .tile .field-hint { max-width: 100%; font-size: var(--type-caption); }
  .preview { display: grid; place-items: center; margin-bottom: .25rem; }
  .emoji .preview { width: 2.75rem; height: 2.75rem; }
  .sticker .preview { width: 6rem; height: 6rem; }
  .preview :global(img) { max-width: 100%; max-height: 100%; object-fit: contain; }
  .actions { position: absolute; top: .3rem; right: .3rem; display: flex; gap: .2rem; opacity: 0; transition: opacity .15s; }
  .tile:hover .actions, .tile:focus-within .actions { opacity: 1; }
  @media (hover: none) { .actions { opacity: 1; } }
  .rename { display: grid; gap: .3rem; width: 100%; }
  .rename-actions { display: flex; justify-content: center; gap: .25rem; }
  .empty { margin: 0; padding: 1.5rem; border: 1px dashed var(--border); border-radius: var(--radius-md); text-align: center; }

  @media (max-width: 480px) {
    .composer { grid-template-columns: minmax(0, 1fr); }
    .drop { justify-self: center; }
  }
</style>
