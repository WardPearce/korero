import { defaultTreeAdapter, parseFragment, type DefaultTreeAdapterTypes } from "parse5";
import { uuid, uuidBody } from "../protocol";

// Server-side mirror of the client's DOMPurify allowlist (frontend/src/lib/chat/rich-chat.ts).
// Clients still sanitize on render; this keeps stored and relayed markup safe for any client.
const allowedTags = new Set(["p", "br", "strong", "b", "em", "i", "u", "s", "del", "code", "pre",
  "blockquote", "ul", "ol", "li", "a", "span"]);
/** A mention pill names an account or a role by ID; clients resolve the label. */
export const mentionAttribute = new RegExp(`^(account|role):${uuidBody}$`);
// Elements whose content is never shown as chat text.
const droppedTags = new Set(["script", "style", "template", "iframe", "frame", "frameset", "object", "embed", "noscript",
  "noembed", "noframes", "textarea", "title", "xmp", "plaintext", "svg", "math", "select", "head", "link", "meta", "base"]);
const escapeText = (text: string) => text.replace(/</g, "&lt;").replace(/>/g, "&gt;");

const rewriter = new HTMLRewriter()
  .on("*", {
    element(element) {
      const tag = element.tagName.toLowerCase();
      if (droppedTags.has(tag)) { element.remove(); return; }
      if (!allowedTags.has(tag)) { element.removeAndKeepContent(); return; }
      const attributes = [...element.attributes].map(([name, value]) => [name.toLowerCase(), value] as const);
      const counts = new Map<string, number>();
      for (const [name] of attributes) counts.set(name, (counts.get(name) ?? 0) + 1);
      for (const [name, value] of attributes) {
        // A repeated name is dropped entirely: `removeAttribute` deletes the first copy, which could
        // leave a later, unchecked copy behind.
        const keep = counts.get(name) === 1 && ((tag === "a" && name === "href" && /^https?:\/\//i.test(value.trim())) ||
          (tag === "ol" && name === "start" && /^\d{1,6}$/.test(value.trim())) ||
          (tag === "span" && ((name === "data-mention" && mentionAttribute.test(value)) ||
            (name === "data-emoji" && uuid.test(value)))));
        if (!keep) while (element.hasAttribute(name)) element.removeAttribute(name);
      }
    },
    comments(comment) { comment.remove(); },
  })
  .onDocument({
    // Removing a tag must not let surrounding text form a new one, as in `<<x>script>`.
    text(text) { if (text.text) text.replace(escapeText(text.text), { html: true }); },
    comments(comment) { comment.remove(); },
    doctype() {},
  });

/** The text a reader sees in sanitized markup, parsed with the same character reference and tree rules as a browser. */
function visibleText(clean: string) {
  const { childNodes } = parseFragment(clean);
  const text: string[] = [];
  const parents: { children: DefaultTreeAdapterTypes.ChildNode[]; index: number }[] = [{ children: childNodes, index: 0 }];
  // A message can nest many tags; walk iteratively so its depth cannot overflow the call stack.
  while (parents.length) {
    const parent = parents.at(-1)!;
    const node = parent.children[parent.index++];
    if (!node) parents.pop();
    else if (defaultTreeAdapter.isTextNode(node)) text.push(node.value);
    else if (defaultTreeAdapter.isElementNode(node) && node.childNodes.length) parents.push({ children: node.childNodes, index: 0 });
  }
  return text.join("");
}

/** Returns allowlisted chat markup, or null when nothing visible remains. */
export function sanitizeChatHtml(html: string): string | null {
  const clean = rewriter.transform(html);
  return visibleText(clean).trim() ? clean : null;
}

const withoutWhitespace = (value: string) => value.replace(/\s+/gu, "");

/**
 * Sanitized markup for a message whose plain form is `text`, or null when the markup shows something else. Notifications,
 * reply previews and search read `text`, so markup that says something different could hide what the sender wrote.
 * Only whitespace may differ, since blocks and line breaks become markup.
 */
export function sanitizeChatHtmlFor(text: string, html: string): string | null {
  const clean = rewriter.transform(html);
  const visible = withoutWhitespace(visibleText(clean));
  return visible && visible === withoutWhitespace(text) ? clean : null;
}
