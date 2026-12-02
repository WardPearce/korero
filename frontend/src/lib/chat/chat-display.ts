import { createContext } from "svelte";

export interface ChatDisplay {
  density: "comfortable" | "compact";
  showAvatars: boolean;
  showTimestamps: boolean;
  groupMessages: boolean;
  /** Load images, videos and link cards when a message appears rather than on request. */
  previewMedia: boolean;
  /** Tell others when this device is writing a message. Received indicators always show. */
  sendTypingIndicators: boolean;
}

export const defaultChatDisplay: Readonly<ChatDisplay> = {
  density: "comfortable",
  showAvatars: true,
  showTimestamps: true,
  groupMessages: false,
  previewMedia: true,
  sendTypingIndicators: true,
};

const storageKey = "korero:chat-display";

export function readChatDisplay(): ChatDisplay {
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) ?? "null") as Partial<ChatDisplay> | null;
    return {
      density: saved?.density === "compact" ? "compact" : defaultChatDisplay.density,
      showAvatars: typeof saved?.showAvatars === "boolean" ? saved.showAvatars : defaultChatDisplay.showAvatars,
      showTimestamps: typeof saved?.showTimestamps === "boolean" ? saved.showTimestamps : defaultChatDisplay.showTimestamps,
      groupMessages: typeof saved?.groupMessages === "boolean" ? saved.groupMessages : defaultChatDisplay.groupMessages,
      previewMedia: typeof saved?.previewMedia === "boolean" ? saved.previewMedia : defaultChatDisplay.previewMedia,
      sendTypingIndicators: typeof saved?.sendTypingIndicators === "boolean" ? saved.sendTypingIndicators : defaultChatDisplay.sendTypingIndicators,
    };
  } catch {
    return { ...defaultChatDisplay };
  }
}

export function saveChatDisplay(value: ChatDisplay): boolean {
  try {
    localStorage.setItem(storageKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

export const [getChatDisplay, setChatDisplay] = createContext<{
  readonly value: Readonly<ChatDisplay>;
  update(value: ChatDisplay): boolean;
}>();
