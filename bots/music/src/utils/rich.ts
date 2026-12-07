/** Who a mention names. */
export interface MentionTarget {
  accountId: string;
  displayName: string;
}

/**
 * A chat message with formatting. `text` is the plain form that notifications, reply previews and search read; the
 * server drops `html` unless it shows the same words (whitespace aside), so both are built from one tree.
 */
export interface RichMessage {
  text: string;
  html?: string;
  mentions?: { accounts: string[] };
}

/** What the bot can post: plain text or a rich message. */
export type Content = string | RichMessage;

/** A piece of a line: plain text, or formatting around other pieces. */
export type Inline =
  | string
  | { kind: "strong" | "em" | "code"; children: Inline[] }
  | { kind: "link"; href: string; children: Inline[] }
  | { kind: "mention"; who: MentionTarget };

export const bold = (...children: Inline[]): Inline => ({ kind: "strong", children });
export const italic = (...children: Inline[]): Inline => ({ kind: "em", children });
export const code = (text: string): Inline => ({ kind: "code", children: [text] });
/** Only http(s) links survive the server's sanitizer; anything else is shown as plain text. */
export const link = (href: string, ...children: Inline[]): Inline =>
  /^https?:\/\//i.test(href) ? { kind: "link", href, children } : { kind: "em", children };
/** A mention pill; clients show the account's current name, and the account is notified when the message is sent. */
export const mention = (who: MentionTarget): Inline => ({ kind: "mention", who });

const escapeHtml = (value: string) =>
  value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function render(parts: Inline[], mentions: Set<string>): { text: string; html: string } {
  let text = "";
  let html = "";
  for (const part of parts) {
    if (typeof part === "string") {
      text += part;
      html += escapeHtml(part);
    } else if (part.kind === "mention") {
      const label = `@${part.who.displayName}`;
      mentions.add(part.who.accountId);
      text += label;
      html += `<span data-mention="account:${escapeHtml(part.who.accountId)}">${escapeHtml(label)}</span>`;
    } else {
      const inner = render(part.children, mentions);
      text += inner.text;
      html += part.kind === "link"
        ? `<a href="${escapeHtml(part.href)}">${inner.html}</a>`
        : `<${part.kind}>${inner.html}</${part.kind}>`;
    }
  }
  return { text, html };
}

/** Builds a message from lines of pieces. */
export function rich(...lines: Inline[][]): RichMessage {
  const mentions = new Set<string>();
  const rendered = lines.map((line) => render(line, mentions));
  return {
    text: rendered.map(({ text }) => text).join("\n"),
    html: rendered.map(({ html }) => html).join("<br>"),
    ...(mentions.size ? { mentions: { accounts: [...mentions] } } : {}),
  };
}

export const plainText = (content: Content) => typeof content === "string" ? content : content.text;

/** The server's limit on a message's markup. */
const maxHtmlLength = 32_768;

/** Fits text within `max` characters. Cutting markup could break it, so an over-long rich message becomes plain text. */
export function fit(content: Content, max: number): RichMessage {
  const message = typeof content === "string" ? { text: content } : content;
  if (message.text.length <= max && (message.html?.length ?? 0) <= maxHtmlLength) return message;
  return { text: message.text.length > max ? `${message.text.slice(0, max - 1)}…` : message.text };
}
