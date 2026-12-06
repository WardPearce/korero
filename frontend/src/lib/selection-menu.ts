/** The page's selected text when it is non-empty and touches `element`. */
export function selectedTextIn(element: Element) {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || !selection.rangeCount || !selection.getRangeAt(0).intersectsNode(element)) return "";
  return selection.toString();
}

/**
 * A pointer-up handler that opens the element's right-click menu where the pointer was released, once a mouse drag,
 * double-click or shift-click has highlighted text in it. Touch keeps the platform's own selection handles.
 */
export function openMenuOnSelection(event: PointerEvent) {
  if (event.pointerType !== "mouse" || event.button !== 0) return;
  const element = event.currentTarget;
  if (!(element instanceof HTMLElement)) return;
  // Clicking a control inside the area does its own thing.
  if (event.target instanceof Element && event.target.closest("button, a[href], input, select, [role='button']")) return;
  const { clientX, clientY } = event;
  // The selection settles after pointer-up, as a double-click word selection does.
  setTimeout(() => {
    if (!element.isConnected || !selectedTextIn(element).trim()) return;
    element.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX, clientY, button: 2 }));
  });
}
