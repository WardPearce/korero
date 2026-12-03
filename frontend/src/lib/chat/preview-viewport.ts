type PreviewViewport = { observer: IntersectionObserver; pending: Map<Element, () => void> };
const viewports = new WeakMap<Element, PreviewViewport>();

/** Starts a preview once its row is close to the chat viewport. */
export function nearChatViewport(element: HTMLElement, load: () => void) {
  const root = element.closest(".chat-log");
  if (!root) {
    load();
    return;
  }
  let viewport = viewports.get(root);
  if (!viewport) {
    const pending = new Map<Element, () => void>();
    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const callback = pending.get(entry.target);
        pending.delete(entry.target);
        observer.unobserve(entry.target);
        callback?.();
      }
    }, { root, rootMargin: "160px 0px" });
    viewport = { observer, pending };
    viewports.set(root, viewport);
  }
  const { observer, pending } = viewport;
  pending.set(element, load);
  observer.observe(element);
  return () => {
    pending.delete(element);
    observer.unobserve(element);
  };
}
