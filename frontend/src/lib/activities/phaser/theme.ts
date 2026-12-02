/** Colours game scenes draw with, taken from the active Korero theme so boards follow light, dark and custom themes. */
export interface BoardTheme {
  dark: boolean;
  background: number;
  surface: number;
  muted: number;
  border: number;
  text: number;
  mutedText: number;
  primary: number;
  accent: number;
  success: number;
  danger: number;
  warning: number;
  /** Font stack for in-canvas labels. */
  font: string;
  reducedMotion: boolean;
}

const fallback: BoardTheme = { dark: true, background: 0x0b1116, surface: 0x19262e, muted: 0x111c22, border: 0x253640, text: 0xeef5f7,
  mutedText: 0xa6b8c2, primary: 0x5fe3c8, accent: 0xefc56b, success: 0x74d69b, danger: 0xff8f96, warning: 0xf7a462,
  font: "system-ui, sans-serif", reducedMotion: false };

/** Resolves any CSS colour to 0xRRGGBB by painting it, which works for hex, rgb(), oklch() and color-mix(). */
function resolver() {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const probe = document.createElement("span");
  probe.style.display = "none";
  document.body.append(probe);
  return {
    color(variable: string, fallbackValue: number) {
      if (!context) return fallbackValue;
      probe.style.color = `var(${variable})`;
      const value = getComputedStyle(probe).color;
      if (!value) return fallbackValue;
      context.clearRect(0, 0, 1, 1);
      context.fillStyle = "#000";
      context.fillStyle = value;
      context.fillRect(0, 0, 1, 1);
      const [red, green, blue] = context.getImageData(0, 0, 1, 1).data;
      return ((red ?? 0) << 16) | ((green ?? 0) << 8) | (blue ?? 0);
    },
    done() { probe.remove(); },
  };
}

export function readBoardTheme(): BoardTheme {
  if (typeof document === "undefined") return fallback;
  const read = resolver();
  try {
    return {
      dark: document.documentElement.classList.contains("dark"),
      background: read.color("--background", fallback.background),
      surface: read.color("--card", fallback.surface),
      muted: read.color("--muted", fallback.muted),
      border: read.color("--border", fallback.border),
      text: read.color("--foreground", fallback.text),
      mutedText: read.color("--muted-foreground", fallback.mutedText),
      primary: read.color("--primary", fallback.primary),
      accent: read.color("--accent", fallback.accent),
      success: read.color("--success", fallback.success),
      danger: read.color("--destructive", fallback.danger),
      warning: read.color("--warning", fallback.warning),
      font: getComputedStyle(document.body).fontFamily || fallback.font,
      reducedMotion: matchMedia("(prefers-reduced-motion: reduce)").matches,
    };
  } finally { read.done(); }
}

/** Calls `listener` whenever the app's theme or motion preference changes. Returns a function that stops watching. */
export function watchBoardTheme(listener: (theme: BoardTheme) => void) {
  const update = () => listener(readBoardTheme());
  const observer = new MutationObserver(update);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style", "data-glass"] });
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  motion.addEventListener("change", update);
  return () => {
    observer.disconnect();
    motion.removeEventListener("change", update);
  };
}

/** Mixes two colours; `amount` 0 is `from`, 1 is `to`. */
export function mix(from: number, to: number, amount: number) {
  const channel = (shift: number) => Math.round(((from >> shift) & 255) * (1 - amount) + ((to >> shift) & 255) * amount);
  return (channel(16) << 16) | (channel(8) << 8) | channel(0);
}

export const cssColor = (color: number) => `#${color.toString(16).padStart(6, "0")}`;
