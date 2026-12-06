import { desktopApp, desktopEditAction, type EditAction } from "#lib/connection/platform";

/** Whether a menu can paste: the desktop app pastes natively, browsers need the async clipboard API. */
export function canPasteFromMenu() {
  return desktopApp() || typeof navigator !== "undefined" && Boolean(navigator.clipboard?.read || navigator.clipboard?.readText);
}

/** The clipboard's contents as paste data: text, markup and images, as a keyboard paste would carry. */
async function readClipboard() {
  const data = new DataTransfer();
  if (navigator.clipboard.read) {
    for (const item of await navigator.clipboard.read()) {
      for (const type of item.types) {
        const blob = await item.getType(type);
        if (type === "text/plain" || type === "text/html") data.setData(type, await blob.text());
        else if (type.startsWith("image/")) data.items.add(new File([blob], `pasted.${type.slice(6)}`, { type }));
      }
    }
  } else {
    data.setData("text/plain", await navigator.clipboard.readText());
  }
  return data;
}

/**
 * Runs a clipboard command on `target`, the focused field holding the selection. The desktop app uses its native
 * commands; a browser copies and cuts the selection and replays the clipboard as a paste event, so the field's own
 * paste handling (sanitising markup, attaching files) applies. Returns false when the browser refused.
 */
export async function runEditAction(action: EditAction, target: HTMLElement) {
  if (desktopEditAction(action)) return true;
  if (action !== "paste") return document.execCommand(action);
  try {
    const clipboardData = await readClipboard();
    target.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
    return true;
  } catch {
    return false;
  }
}
