/** A regex character-class fragment for invisible formatting characters disallowed in names. */
// ZWJ and ZWNJ remain available for emoji sequences and scripts that need them.
export const invisibleNameCharacters = "\\u00ad\\u061c\\u180e\\u200b\\u200e\\u200f\\u202a-\\u202e\\u2060-\\u2064\\u2066-\\u206f\\ufeff\\ufff9-\\ufffb";
