/** Sorts entries by their position in the user's saved server order. Unlisted servers go last, in their given order. */
export function sortByServerOrder<T extends { origin: string }>(entries: T[], order: readonly string[] | undefined) {
  if (!order?.length) return entries;
  const positions = new Map(order.map((origin, index) => [origin, index]));
  const end = order.length;
  return [...entries].sort((a, b) => (positions.get(a.origin) ?? end) - (positions.get(b.origin) ?? end));
}

/** Moves `source` next to `target`, or returns undefined when that changes nothing. */
export function moveServer(origins: readonly string[], source: string, target: string, after: boolean) {
  if (source === target || !origins.includes(source) || !origins.includes(target)) return;
  const next = origins.filter((origin) => origin !== source);
  next.splice(next.indexOf(target) + Number(after), 0, source);
  if (next.every((origin, index) => origin === origins[index])) return;
  return next;
}
