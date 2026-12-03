import { Node } from "@tiptap/core";

/** An inline, atomic `@name` pill stored as `<span data-mention="kind:target">@label</span>`. */
export const MentionNode = Node.create({
  name: "mention",
  group: "inline",
  inline: true,
  atom: true,
  selectable: false,
  addAttributes() {
    return {
      mention: { default: null, parseHTML: (element) => element.getAttribute("data-mention"), renderHTML: () => ({}) },
      label: { default: "", parseHTML: (element) => element.textContent?.replace(/^@/, "") ?? "", renderHTML: () => ({}) },
    };
  },
  parseHTML() {
    return [{ tag: "span[data-mention]" }];
  },
  renderHTML({ node }) {
    return ["span", { "data-mention": node.attrs.mention }, `@${node.attrs.label}`];
  },
  renderText({ node }) {
    return `@${node.attrs.label}`;
  },
});
