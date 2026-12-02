const emojiCharacters = /^[\p{Extended_Pictographic}\p{Regional_Indicator}\p{Emoji_Component}‍️⃣]+$/u;
const emojiBase = /[\p{Extended_Pictographic}\p{Regional_Indicator}⃣]/u;
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Accepts exactly one emoji grapheme, including ZWJ sequences, flags, keycaps and skin tones. */
export function isEmoji(value: string) {
  if (!emojiCharacters.test(value) || !emojiBase.test(value)) return false;
  const iterator = graphemes.segment(value)[Symbol.iterator]();
  return !iterator.next().done && iterator.next().done === true;
}
