/** Keeps entries in order while their serialized JSON array fits the byte budget. */
export function withinBudget<T>(entries: readonly T[], budget: number) {
  const result: T[] = [];
  let bytes = 1;
  for (const entry of entries) {
    bytes += Buffer.byteLength(JSON.stringify(entry)) + 1;
    if (bytes > budget) break;
    result.push(entry);
  }
  return result;
}
