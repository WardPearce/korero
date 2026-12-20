import { popupControl, windowControl } from "#lib/connection/platform";
import { addPopupTitleBar } from "./screen-popout";

const callWindowName = "korero-call";

/** The call stays in the main renderer so the pop-out can use its live media streams. */
export function openCallWindow(title: string, onClose: () => void, customTitleBar: boolean) {
  const popup = window.open("about:blank", callWindowName, "popup,width=620,height=460");
  if (!popup || popup.closed) return;

  try {
    const doc = popup.document;
    doc.title = title;
    // Create the portal target in the app's DOM realm, where Svelte and Bits UI run.
    const body = document.createElement("body");
    doc.body.replaceWith(body);
    for (const style of document.head.querySelectorAll('link[rel="stylesheet"], style')) {
      const copy = style.cloneNode(true);
      if (style instanceof HTMLLinkElement && copy instanceof HTMLLinkElement) copy.href = style.href;
      doc.head.append(copy);
    }

    const root = document.documentElement;
    const syncAppearance = () => {
      doc.documentElement.lang = root.lang;
      doc.documentElement.className = root.className;
      doc.documentElement.style.cssText = root.style.cssText;
      for (const attr of ["data-glass", "data-image"]) doc.documentElement.toggleAttribute(attr, root.hasAttribute(attr));
    };
    syncAppearance();
    const appearance = new MutationObserver(syncAppearance);
    appearance.observe(root, { attributeFilter: ["style", "class", "lang", "data-glass", "data-image"] });

    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      appearance.disconnect();
      window.clearInterval(checkClosed);
      window.removeEventListener("pagehide", close);
      popup.removeEventListener("pagehide", finish);
      onClose();
    };
    const close = () => {
      finish();
      popup.close();
    };
    const checkClosed = window.setInterval(() => { if (popup.closed) finish(); }, 500);
    window.addEventListener("pagehide", close);
    popup.addEventListener("pagehide", finish);
    return {
      body,
      close,
      attachTitleBar: customTitleBar ? (header: HTMLElement) => addPopupTitleBar(header, callWindowName, close) : undefined,
      setMainCaptureSetupOpen(open: boolean) {
        popupControl(callWindowName, open ? "unpin" : "pin");
        if (open) windowControl("focus");
      },
    };
  } catch {
    popup.close();
  }
}
