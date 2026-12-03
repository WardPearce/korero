import { Node } from "@tiptap/core";
import { customEmojiNodeName, isCustomEmojiId } from "./custom-emojis";

/** Options for {@link CustomEmojiNode}. `image` resolves an emoji's data URL for the editor preview. */
export interface CustomEmojiNodeOptions {
  image: (id: string) => Promise<string | undefined>;
}

/**
 * A server emoji in the composer. It saves as `<span data-emoji="ID">:name:</span>` and its plain text is `:name:`,
 * matching what the server accepts and what other clients render.
 */
export const CustomEmojiNode = Node.create<CustomEmojiNodeOptions>({
  name: customEmojiNodeName,
  group: "inline",
  inline: true,
  atom: true,
  selectable: false,
  addOptions() {
    return { image: async () => undefined };
  },
  addAttributes() {
    return {
      id: { default: null, parseHTML: (element) => element.getAttribute("data-emoji"), renderHTML: () => ({}) },
      name: { default: "", parseHTML: (element) => element.textContent?.replace(/^:|:$/g, "") ?? "", renderHTML: () => ({}) },
    };
  },
  parseHTML() {
    return [{ tag: "span[data-emoji]", getAttrs: (element) => isCustomEmojiId(element.getAttribute("data-emoji")) ? null : false }];
  },
  renderHTML({ node }) {
    return ["span", { "data-emoji": node.attrs.id }, `:${node.attrs.name}:`];
  },
  renderText({ node }) {
    return `:${node.attrs.name}:`;
  },
  addNodeView() {
    return ({ node }) => {
      const dom = document.createElement("span");
      const label = `:${node.attrs.name}:`;
      dom.className = "composer-custom-emoji";
      dom.textContent = label;
      void this.options.image(node.attrs.id).then((source) => {
        if (!source) return;
        const image = document.createElement("img");
        image.src = source;
        image.alt = label;
        image.dataset.tooltip = label;
        image.draggable = false;
        dom.replaceChildren(image);
      });
      return { dom };
    };
  },
});
