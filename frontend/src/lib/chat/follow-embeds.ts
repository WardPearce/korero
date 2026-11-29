const resizeEvent = "chatembedresize";

/** Svelte attachment for an embed container: reports height changes, such as an image finishing loading, to the chat log. */
export function announceEmbedSize(element: HTMLElement) {
  let height = element.offsetHeight;
  const observer = new ResizeObserver(() => {
    if (element.offsetHeight === height) return;
    height = element.offsetHeight;
    element.dispatchEvent(new Event(resizeEvent, { bubbles: true }));
  });
  observer.observe(element);
  return () => observer.disconnect();
}

/**
 * Keeps a chat log scrolled to its newest message while embeds above it grow, when the reader was
 * already there. `following` reports whether the log was at the bottom before the change.
 */
export function followEmbeds(log: HTMLElement, following: () => boolean) {
  const keepLatest = () => { if (following()) log.scrollTop = log.scrollHeight; };
  log.addEventListener(resizeEvent, keepLatest);
  return () => log.removeEventListener(resizeEvent, keepLatest);
}
