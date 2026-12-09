<script lang="ts">
  import { _, locale } from "#lib/i18n";
  import { timeFormat, timeOptions } from "#lib/time-format";
  import { sanitizeChatMarkup, textLinkParts } from "#lib/chat/rich-chat";
  import { hasTimestamps, refreshRelativeTimestamps, renderTimestamps } from "#lib/chat/chat-timestamps";
  import { parseMention, type MentionKind } from "#lib/chat/mentions";
  import { isCustomEmojiId } from "#lib/chat/custom-emojis";
  import { getWorkspace } from "#lib/workspace";

  let { text, html, edited, onlink, mention, onpickmention, origin }: {
    text: string;
    html?: string;
    origin?: string;
    /** When the message was last edited; shows an "(edited)" label at the end of its text. */
    edited?: number | null;
    onlink?: (url: string) => void;
    /** Resolves a mention pill's current label and whether it refers to the reader. */
    mention?: (kind: MentionKind, target: string) => { label?: string; me: boolean };
    /** Makes mention pills clickable, as when someone's name is clicked: inserts the mention into the composer. */
    onpickmention?: (mention: { kind: MentionKind; target: string; label: string }) => void;
  } = $props();
  const formatted = $derived(html ? sanitizeChatMarkup(html) : undefined);
  const timestamps = $derived(hasTimestamps(text));
  const links = $derived(/\b(?:https?:\/\/|www\.)/i.test(text));
  const workspace = getWorkspace();
  const editedTitle = $derived(edited ? $_("chat.edited", { date: new Date(edited).toLocaleString($locale, $timeOptions) }) : "");

  /** Puts the label in the last paragraph or list item so it flows after the text; after a code block it sits below. */
  function appendEditedLabel(fragment: DocumentFragment, inline: boolean) {
    if (!editedTitle) return;
    const label = document.createElement("span");
    label.className = "chat-edited";
    label.dataset.tooltip = editedTitle;
    let target: Element | null = fragment.lastElementChild;
    while (target?.lastElementChild && /^(UL|OL|LI|BLOCKQUOTE)$/.test(target.tagName)) target = target.lastElementChild;
    if (!inline && target && /^(P|LI)$/.test(target.tagName)) target.append(label);
    else fragment.append(label);
  }

  function addTextLinks(fragment: DocumentFragment) {
    const walker = document.createTreeWalker(fragment, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    while (walker.nextNode()) {
      const node = walker.currentNode as Text;
      if (!node.parentElement?.closest("a, code, pre")) nodes.push(node);
    }
    for (const node of nodes) {
      const parts = textLinkParts(node.data);
      if (!parts.some((part) => part.url)) continue;
      const replacement = document.createDocumentFragment();
      for (const part of parts) {
        if (!part.url) {
          replacement.append(part.text);
          continue;
        }
        const link = document.createElement("a");
        link.href = part.url;
        link.target = "_blank";
        link.rel = "noopener noreferrer";
        link.textContent = part.text;
        replacement.append(link);
      }
      node.replaceWith(replacement);
    }
  }

  /** Swaps each custom emoji span for its image once it loads; unknown or deleted emojis keep their `:name:` text. */
  function renderCustomEmojis(fragment: DocumentFragment) {
    const spans = [...fragment.querySelectorAll<HTMLElement>("span[data-emoji]")];
    for (const span of spans) {
      const id = span.dataset.emoji;
      if (!isCustomEmojiId(id)) continue;
      span.classList.add("custom-emoji-text");
      void workspace.customEmojiImage(id, origin).then((source) => {
        if (!source || !span.isConnected) return;
        const image = document.createElement("img");
        image.className = "custom-emoji";
        image.src = source;
        image.alt = span.textContent ?? "";
        image.dataset.tooltip = image.alt;
        image.draggable = false;
        span.replaceChildren(image);
      });
    }
    return spans.length > 0;
  }

  /** True when the message is only emojis, custom or Unicode, so they can be shown larger. */
  function emojiOnly(fragment: DocumentFragment) {
    const copy = fragment.cloneNode(true) as DocumentFragment;
    for (const span of copy.querySelectorAll("span[data-emoji]")) span.remove();
    const rest = copy.textContent ?? "";
    return !rest.trim() || /^(?:\p{Extended_Pictographic}|\p{Emoji_Component}|\u200d|\ufe0f|\s)+$/u.test(rest) && !/\d|#|\*/.test(rest);
  }

  function renderMessage(element: HTMLElement) {
    const fragment = formatted ? formatted.cloneNode(true) as DocumentFragment : document.createDocumentFragment();
    if (!formatted) fragment.append(text);
    renderTimestamps(fragment, $timeFormat);
    const hasCustomEmojis = renderCustomEmojis(fragment);
    element.classList.toggle("emoji-only", hasCustomEmojis && emojiOnly(fragment));
    appendEditedLabel(fragment, !formatted);
    for (const pill of fragment.querySelectorAll<HTMLElement>("span[data-mention]")) {
      const parsed = parseMention(pill.dataset.mention);
      const resolved = parsed && mention?.(parsed.kind, parsed.target);
      if (resolved?.label) pill.textContent = `@${resolved.label}`;
      pill.classList.add("chat-mention");
      if (resolved?.me) pill.classList.add("mine");
      const pick = onpickmention;
      if (parsed && pick) {
        const label = resolved?.label ?? pill.textContent?.replace(/^@/, "") ?? "";
        pill.tabIndex = 0;
        pill.setAttribute("role", "button");
        pill.setAttribute("aria-label", $_("chat.message.mention", { name: label }));
        pill.addEventListener("click", () => pick({ ...parsed, label }));
        pill.addEventListener("keydown", (event) => {
          if (event.key !== "Enter" && event.key !== " ") return;
          event.preventDefault();
          pick({ ...parsed, label });
        });
      }
    }
    // Plain URLs become links in every message, so they share the link colour.
    addTextLinks(fragment);
    const confirm = onlink;
    if (confirm) {
      for (const link of fragment.querySelectorAll<HTMLAnchorElement>("a[href]")) {
        const destination = link.href;
        // Keep the destination out of href so alternate click actions also require confirmation.
        const button = document.createElement("button");
        button.type = "button";
        button.setAttribute("role", "link");
        button.append(...link.childNodes);
        button.addEventListener("click", () => confirm(destination));
        link.replaceWith(button);
      }
    }
    element.replaceChildren(fragment);
    return refreshRelativeTimestamps(element);
  }
</script>

{#if formatted}
  <div class="rich-message" {@attach renderMessage}></div>
{:else if (links || timestamps) && text}
  <p class="rich-message" {@attach renderMessage}></p>
{:else if text}
  <p>{text}{#if edited}<span class="chat-edited" data-tooltip={editedTitle}></span>{/if}</p>
{:else if edited}
  <p><span class="chat-edited" data-tooltip={editedTitle}></span></p>
{/if}

<style>
  :global(.chat-edited) { margin-inline-start: .3em; color: var(--muted-foreground); font-size: var(--type-small); user-select: none; white-space: nowrap; }
  /* Generated text keeps the label out of the message's copied and searchable text. */
  :global(.chat-edited)::after { content: "(edited)"; }
  .rich-message { overflow-wrap: anywhere; }
  .rich-message :global(img.custom-emoji) { display: inline-block; width: auto; height: 1.375em; max-width: 4em; vertical-align: -.3em; object-fit: contain; }
  .rich-message:global(.emoji-only) { font-size: 1.6em; line-height: 1.2; }
  .rich-message:global(.emoji-only) :global(img.custom-emoji) { height: 1.75em; }
  .rich-message > :global(* + *) { margin-block-start: .35em; }
  .rich-message :global(a), .rich-message :global(button[role="link"]) { color: var(--primary); text-decoration: underline; }
  .rich-message :global(button[role="link"]) { display: inline; text-align: inherit; overflow-wrap: anywhere; }
  .rich-message :global(blockquote) { border-inline-start: 2px solid var(--border); padding-inline-start: .65em; }
  .rich-message :global(ul), .rich-message :global(ol) { padding-inline-start: 1.45em; }
  .rich-message :global(ul) { list-style: disc; }
  .rich-message :global(ol) { list-style: decimal; }
  .rich-message :global(code), .rich-message :global(pre) { background: var(--background); border-radius: var(--radius-sm); }
  .rich-message :global(code) { padding: .12em .3em; }
  .rich-message :global(pre) { overflow-x: auto; padding: .5em .65em; }
  .rich-message :global(pre code) { padding: 0; }
  .rich-message :global(.chat-mention) { padding: 0 .2em; border-radius: var(--radius-sm); background: color-mix(in srgb, var(--primary) 18%, transparent); color: var(--primary); font-weight: 600; }
  .rich-message :global(.chat-mention[role="button"]) { cursor: pointer; }
  .rich-message :global(.chat-mention[role="button"]:not(.mine):hover) { background: color-mix(in srgb, var(--primary) 28%, transparent); }
  .rich-message :global(.chat-mention.mine) { background: color-mix(in srgb, var(--primary) 32%, transparent); color: var(--foreground); }
  .rich-message :global(.chat-timestamp) { padding: .05em .3em; border-radius: var(--radius-sm); background: color-mix(in srgb, var(--primary) 16%, transparent); color: var(--foreground); cursor: help; white-space: nowrap; }
</style>
