import { browser } from "$app/environment";
import { MediaQuery } from "svelte/reactivity";
import { applySystemBars } from "./system-bars";
import logo from "../../static/korero-logo.svg?raw";

export const colorFields = [
  ["background", "appearance.colors.background"], ["panel", "appearance.colors.panel"], ["surface", "appearance.colors.surface"],
  ["text", "appearance.colors.text"], ["mutedText", "appearance.colors.mutedText"], ["border", "appearance.colors.border"], ["input", "appearance.colors.input"],
  ["primary", "appearance.colors.primary"], ["secondary", "appearance.colors.secondary"], ["accent", "appearance.colors.accent"], ["success", "appearance.colors.success"],
  ["danger", "appearance.colors.danger"], ["warning", "appearance.colors.warning"], ["info", "appearance.colors.info"],
] as const;

type Color = (typeof colorFields)[number][0];
type Colors = Record<Color, string>;
type Density = "compact" | "comfortable" | "spacious";
export type Theme = {
  name: string;
  scheme: "light" | "dark";
  colors: Colors;
  radius: number;
  density: Density;
  textSize: number;
  /** Background image URL or data URI; an empty string means no image. */
  image: string;
};
export type SavedTheme = Theme & { id: string };
export type Appearance = {
  active: string;
  custom: SavedTheme[];
  glassmorphism: boolean;
  /** Frosted glass strength, from `glassIntensityRange.min` (subtle) to `.max` (most see-through). */
  glassIntensity: number;
  nativeTitleBar: boolean;
  /** Switch between `lightTheme` and `darkTheme` to match the device's light or dark mode, instead of using `active`. */
  followSystem: boolean;
  lightTheme: string;
  darkTheme: string;
};

export const glassIntensityRange = { min: 10, max: 100, default: 60 } as const;

function glassIntensity(value: unknown) {
  const { min, max } = glassIntensityRange;
  return typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(min, Math.round(value))) : glassIntensityRange.default;
}

/** Surface opacities and blur for frosted glass. Opacity floors keep muted text readable at full strength. */
export function glassProperties(intensity: number) {
  const strength = (glassIntensity(intensity) - glassIntensityRange.min) / (glassIntensityRange.max - glassIntensityRange.min);
  const mix = (opaque: number, clear: number) => Math.round(opaque - (opaque - clear) * strength) + "%";
  return {
    "--glass-panel-mix": mix(84, 46),
    "--glass-card-mix": mix(88, 54),
    "--glass-field-mix": mix(82, 44),
    "--glass-overlay-mix": mix(90, 66),
    "--glass-blur-radius": Math.round(10 + 18 * strength) + "px",
  };
}

export const swatchColors = ["primary", "secondary", "accent", "success", "danger", "warning", "info"] as const;

type Swatches = [string, string, string, string, string, string, string];
type Surfaces = [
  background: string, panel: string, surface: string, border: string, input: string,
  text?: string, mutedText?: string,
];
const darkSwatches: Swatches = ["#a2bbff", "#9a95b7", "#bba7ef", "#6fd5a0", "#ff929b", "#f6bf74", "#83d3ee"];
const lightSwatches: Swatches = ["#365ec0", "#625a77", "#7541af", "#217443", "#b73251", "#87540a", "#1c6585"];

function preset(id: string, name: string, scheme: Theme["scheme"], surfaces: Surfaces, swatches: Swatches, radius = 10): SavedTheme {
  const [defaultText, defaultMutedText] = scheme === "dark"
    ? ["#f1f3fa", "#adb7cb"] as const : ["#222638", "#505a6c"] as const;
  const [background, panel, surface, border, input, text = defaultText, mutedText = defaultMutedText] = surfaces;
  const [primary, secondary, accent, success, danger, warning, info] = swatches;
  return { id, name, scheme, radius, density: "comfortable", textSize: 100, image: "", colors: {
    background, panel, surface, border, input, text, mutedText, primary, secondary, accent, success, danger, warning, info,
  } };
}

export const defaultTheme = preset("korero", "Kōrero", "dark",
  ["#0b1116", "#111c22", "#19262e", "#253640", "#66808e", "#eef5f7", "#a6b8c2"],
  ["#5fe3c8", "#86bddb", "#efc56b", "#74d69b", "#ff8f96", "#f7a462", "#7fcdf0"]);

export const playfulThemes = [
  preset("arcade", "Arcade", "dark", ["#100d21", "#1a1232", "#241745", "#44316a", "#8062a8", "#fff2ff", "#cdbbe3"],
    ["#ff76d8", "#6eecff", "#bc95ff", "#83f7a6", "#ff8a9f", "#ffe175", "#79ccff"], 4),
  preset("bubblegum", "Bubblegum", "light", ["#fff0f7", "#f8deed", "#fff9fc", "#e3b6cd", "#a3688c", "#43253e", "#724561"],
    ["#a21564", "#7043a3", "#b52b67", "#25754f", "#ae2743", "#92550a", "#275e9e"], 20),
  preset("terminal", "Terminal", "dark", ["#0a100b", "#101a12", "#152319", "#31533a", "#56835e", "#d2f6d5", "#93bc98"],
    ["#88ff9a", "#55cabe", "#b6e779", "#82ffa2", "#ffa58a", "#f2ce72", "#93dcff"], 0),
  preset("peach-soda", "Peach Soda", "light", ["#fff2e9", "#f9e0d3", "#fff9f4", "#ebc6b6", "#a47261", "#482c2b", "#785044"],
    ["#ad4231", "#89496e", "#ab4a19", "#327443", "#b83148", "#865514", "#286989"], 18),
  preset("vaporwave", "Vaporwave", "dark", ["#211133", "#2c1944", "#362256", "#5a4180", "#997ab8", "#fff1fb", "#d5badf"],
    ["#ff9fdf", "#8bece8", "#b8a5ff", "#9de5b6", "#ff9ac4", "#ffc889", "#87d6ff"], 14),
  preset("matcha-mochi", "Matcha Mochi", "light", ["#f5f7e7", "#e8edce", "#fcfcf1", "#cdd6a8", "#778453", "#303a20", "#535f3b"],
    ["#456126", "#74543b", "#5e6d24", "#297342", "#ab3e49", "#85590c", "#266d77"], 16),
  preset("cherry-cola", "Cherry Cola", "dark", ["#210f17", "#2c1720", "#371d29", "#583444", "#a56883", "#fff0f2", "#d6abb7"],
    ["#ff9dad", "#db91be", "#faac8d", "#91daa9", "#ff8899", "#f8c783", "#96c7ee"], 10),
  preset("cotton-candy", "Cotton Candy", "light", ["#f3efff", "#e8ddfa", "#fff8ff", "#d7c3eb", "#9176a9", "#37254e", "#65517c"],
    ["#7744b3", "#a03778", "#375bb9", "#247447", "#b23264", "#865615", "#246987"], 24),
  preset("campfire", "Campfire", "dark", ["#201713", "#2d2119", "#38291f", "#554034", "#9b7256", "#fff1df", "#d5b79c"],
    ["#ffb67d", "#dd8988", "#ffd186", "#a8cb8a", "#ff9c8d", "#ffe076", "#9bd0e8"], 9),
  preset("lemon-sorbet", "Lemon Sorbet", "light", ["#fff8db", "#f8edbe", "#fffbed", "#e1d18f", "#8e8050", "#38321e", "#61583a"],
    ["#816000", "#5d638a", "#6c7020", "#3d712a", "#ad383c", "#895006", "#265e81"], 18),
  preset("nebula", "Nebula", "dark", ["#0e1026", "#151936", "#201f44", "#3b4270", "#7285bc", "#f2f0ff", "#bdc0e6"],
    ["#a7a3ff", "#8be2e8", "#e6a2ff", "#85deba", "#ffa1ba", "#ffcf96", "#90bfff"], 14),
  preset("mint-chip", "Mint Chip", "light", ["#eaf9f3", "#d8f0e5", "#f6fffb", "#abd7c4", "#588674", "#273c34", "#466255"],
    ["#1f6d54", "#73503b", "#176e70", "#267346", "#a73555", "#895218", "#2c617d"], 15),
  preset("pixel-party", "Pixel Party", "dark", ["#1a1929", "#24233b", "#2c2c48", "#48496a", "#7c83a6", "#fff4f2", "#c8bbd8"],
    ["#ffac70", "#9fe791", "#9aafff", "#80e0ad", "#ff9a98", "#ffe16a", "#90e7ff"], 2),
  preset("pool-party", "Pool Party", "light", ["#e8f9fc", "#d0edf5", "#f5fdff", "#a5d6e2", "#588599", "#1d3846", "#416276"],
    ["#12658b", "#8f376a", "#226e77", "#2c7448", "#af344d", "#865514", "#2453a0"], 20),
  preset("blacklight", "Blacklight", "dark", ["#160d22", "#20122f", "#2c1941", "#4d346b", "#8864a6", "#faefff", "#ceafd9"],
    ["#b3f66c", "#c29aff", "#f7a0ed", "#83f4ac", "#ff91ae", "#ffd383", "#86e1ff"], 6),
];

export const builtInThemes = [
  defaultTheme,
  preset("dark", "Dark", "dark", ["#15171d", "#1b1e26", "#20242e", "#363e50", "#606e86"], darkSwatches),
  preset("light", "Light", "light", ["#f8faff", "#eef1f8", "#ffffff", "#d5dbe8", "#7e899e"], lightSwatches),
  // https://catppuccin.com/palette/ — Latte status colors are darkened for text contrast.
  preset("catppuccin-latte", "Catppuccin Latte", "light", ["#eff1f5", "#dce0e8", "#e6e9ef", "#bcc0cc", "#6c6f85", "#4c4f69", "#5c5f77"],
    ["#8839ef", "#1e66f5", "#179299", "#2b701d", "#c60e35", "#875310", "#1853c9"]),
  preset("catppuccin-frappe", "Catppuccin Frappé", "dark", ["#303446", "#292c3c", "#414559", "#51576d", "#949cbb", "#c6d0f5", "#b5bfe2"],
    ["#ca9ee6", "#babbf1", "#81c8be", "#a6d189", "#e78284", "#e5c890", "#8caaee"]),
  preset("catppuccin-macchiato", "Catppuccin Macchiato", "dark", ["#24273a", "#1e2030", "#363a4f", "#494d64", "#939ab7", "#cad3f5", "#b8c0e0"],
    ["#c6a0f6", "#b7bdf8", "#8bd5ca", "#a6da95", "#ed8796", "#eed49f", "#8aadf4"]),
  preset("catppuccin-mocha", "Catppuccin Mocha", "dark", ["#1e1e2e", "#181825", "#313244", "#45475a", "#9399b2", "#cdd6f4", "#bac2de"],
    ["#cba6f7", "#b4befe", "#94e2d5", "#a6e3a1", "#f38ba8", "#f9e2af", "#89b4fa"]),
  preset("corporate", "Corporate", "light", ["#fafbfd", "#eff2f6", "#ffffff", "#d4dbe5", "#7c8799"],
    ["#397bf4", "#6e7284", "#c43179", "#477800", "#ca3150", "#856000", "#00796f"], 6),
  preset("cupcake", "Cupcake", "light", ["#fff9f4", "#f6eae5", "#fffdfa", "#e4d1cf", "#8d7580"],
    ["#007f78", "#ad5a0a", "#874cc1", "#207a40", "#bf3549", "#9d5800", "#236e8c"], 16),
  preset("cyberpunk", "Cyberpunk", "dark", ["#19171d", "#211d29", "#272230", "#494052", "#786985"],
    ["#c1eb36", "#ad7aff", "#ff76d2", "#80ca79", "#ff7b82", "#ffad56", "#63c8ff"], 4),
  preset("dim", "Dim", "dark", ["#222934", "#292f3a", "#303744", "#465062", "#71819a"],
    ["#7baaff", "#a996ce", "#f18bd9", "#75ca95", "#ff8b87", "#ffc37d", "#70cfff"]),
  // https://draculatheme.com/spec — muted text and red are lightened for contrast.
  preset("dracula", "Dracula", "dark", ["#282a36", "#21222c", "#343746", "#44475a", "#6272a4", "#f8f8f2", "#b6bad0"],
    ["#bd93f9", "#ff79c6", "#8be9fd", "#50fa7b", "#ff7575", "#ffb86c", "#8be9fd"], 12),
  preset("ghibli", "Ghibli", "light", ["#f7eedb", "#eee3ca", "#fff8e9", "#d4c6a7", "#8b7957"],
    ["#586c26", "#526179", "#008073", "#4c741a", "#bc3740", "#8e5e00", "#285faa"], 13),
  preset("midnight", "Midnight", "dark", ["#0e1627", "#131d34", "#192743", "#34466b", "#657ca7"],
    ["#94afff", "#baa5fc", "#8ea5ee", "#73d9b8", "#ff9caa", "#f2c377", "#71ccf8"], 12),
  preset("forest", "Forest", "dark", ["#151e19", "#1b2921", "#233329", "#3c5347", "#648579"],
    ["#8bdb9d", "#c5bd7c", "#a0d1bd", "#8be1ad", "#ff9a91", "#edcb83", "#8bd3cf"], 8),
  preset("sandstone", "Sandstone", "light", ["#f8f0e5", "#eee0d2", "#fff8ef", "#d8c6b6", "#937c6e"],
    ["#945031", "#71596e", "#995141", "#496b33", "#ae373d", "#855400", "#386782"], 8),
  // https://www.nordtheme.com/docs/colors-and-palettes — Aurora red and the input border are lightened for contrast.
  preset("nord", "Nord", "dark", ["#2e3440", "#2a2f3a", "#3b4252", "#4c566a", "#717d94", "#eceff4", "#d8dee9"],
    ["#88c0d0", "#81a1c1", "#b48ead", "#a3be8c", "#d89fa4", "#ebcb8b", "#8fbcbb"]),
  preset("lavender", "Lavender", "light", ["#f9f6ff", "#eee8fa", "#fffcff", "#d9ccec", "#8872a5"],
    ["#6c48ad", "#985488", "#515bbb", "#327649", "#ac3a66", "#88530d", "#256e97"], 18),
  preset("ocean", "Ocean", "dark", ["#111e2a", "#162734", "#1e3141", "#374f62", "#608197"],
    ["#74daeb", "#82b1f6", "#8dcddf", "#70d4af", "#ff909a", "#f8c479", "#7ec6ff"], 12),
  preset("high-contrast", "High Contrast", "dark", ["#000000", "#121212", "#181818", "#828282", "#b0b0b0"],
    ["#fefe56", "#ffffff", "#97c9ff", "#87fc9d", "#ffa6ab", "#ffd67b", "#9adfff"], 2),
  preset("paper", "Paper", "light", ["#fbfaf6", "#efede4", "#ffffff", "#d5d2c7", "#817e73"],
    ["#435573", "#636775", "#5d4a6e", "#32652e", "#a1323b", "#81550d", "#216380"], 3),
  preset("oled", "OLED", "dark", ["#000000", "#0a0a10", "#13131a", "#333343", "#696983", "#f1effa", "#b5b3c9"],
    ["#c0c0ff", "#a7a3bd", "#c2aaf9", "#8bddac", "#ff99a5", "#f8cd8c", "#90d4ee"], 8),
  preset("rosewood", "Rosewood", "dark", ["#21171c", "#2a1e25", "#352732", "#554050", "#907086", "#faf0f6", "#cab6c4"],
    ["#e9add1", "#b4a6da", "#ecb2a6", "#a0d9b2", "#ff92a2", "#f1c481", "#9fcce8"], 12),
  preset("mist", "Mist", "light", ["#edf4fa", "#dfeaf3", "#f8fbfe", "#c1d2df", "#738595", "#25394a", "#4e6173"],
    ["#315c8f", "#57647f", "#376b80", "#31734c", "#ab3d59", "#815919", "#26538a"], 12),
  preset("espresso", "Espresso", "dark", ["#1b1512", "#26201b", "#302720", "#4b3b32", "#917562", "#faeee4", "#c9b7a9"],
    ["#e7b387", "#c0a0aa", "#deb98a", "#a7d298", "#ff9e94", "#f3d18a", "#98c8db"], 8),
  preset("terracotta", "Terracotta", "light", ["#f8ede5", "#eedbcf", "#fff8f1", "#d7b8a6", "#a37b68", "#452e26", "#6e5046"],
    ["#9b472f", "#785876", "#9d4b46", "#4e6f38", "#b72d45", "#875618", "#2f6385"], 10),
  // Accessibility: maximum contrast on white, colour-vision-safe status colours, and a warm low-blue night theme.
  preset("high-contrast-light", "High Contrast Light", "light", ["#ffffff", "#f0f0f0", "#ffffff", "#5c5c5c", "#3d3d3d", "#000000", "#2b2b2b"],
    ["#0033b8", "#3a3a3a", "#7a0099", "#00661c", "#b00000", "#704400", "#00577f"], 2),
  // Okabe–Ito hues: success is blue and danger is vermilion so they stay distinct with red-green colour blindness;
  // primary is reddish purple so buttons never read as either status.
  preset("colorblind-dark", "Color-blind Safe Dark", "dark", ["#16181d", "#1c1f26", "#232731", "#3a4050", "#687189", "#f1f3f8", "#b0b8c8"],
    ["#d48ab5", "#9aa3b8", "#e69f00", "#56b4e9", "#ff7d3b", "#f0e442", "#c9a7dc"]),
  preset("colorblind-light", "Color-blind Safe Light", "light", ["#f8f9fb", "#eceff4", "#ffffff", "#d3d8e2", "#7b8496", "#1d2230", "#4c5466"],
    ["#a3437a", "#5d6475", "#9a5a00", "#0063a3", "#b44c00", "#7a5d00", "#6b4f9e"]),
  preset("night-shift", "Night Shift", "dark", ["#1a1410", "#14100c", "#221a14", "#3d2f22", "#7a6248", "#f5d9b0", "#c9a77c"],
    ["#f2a65a", "#c98a6b", "#e0b061", "#b5c26a", "#ff8a6b", "#f5c56b", "#d9b38c"], 8),
  preset("graphite", "Graphite", "dark", ["#161616", "#1c1c1c", "#232323", "#3a3a3a", "#6b6b6b", "#ededed", "#a8a8a8"],
    ["#e4e4e7", "#a1a1aa", "#d4d4d8", "#8fc79b", "#f29b9b", "#e6c98a", "#9fc0e0"], 6),
  // Ports of well-known editor palettes. Where an official colour falls short of 4.5:1 (text, status) or 3:1 (inputs),
  // it is moved toward white or black just far enough to pass, so the hue stays recognisable.
  // https://github.com/morhetz/gruvbox
  preset("gruvbox-dark", "Gruvbox Dark", "dark", ["#282828", "#1d2021", "#3c3836", "#504945", "#7c6f64", "#ebdbb2", "#bdae93"],
    ["#fe8019", "#83a598", "#d3869b", "#b8bb26", "#fc7c6d", "#fabd2f", "#8ec07c"], 4),
  preset("gruvbox-light", "Gruvbox Light", "light", ["#fbf1c7", "#ebdbb2", "#f9f5d7", "#d5c4a1", "#968875", "#3c3836", "#665c54"],
    ["#af3a03", "#076678", "#8f3f71", "#67630c", "#9d0006", "#86570f", "#396b4d"], 4),
  // https://ethanschoonover.com/solarized/
  preset("solarized-dark", "Solarized Dark", "dark", ["#002b36", "#00212b", "#073642", "#0f4757", "#5f747b", "#eee8d5", "#93a1a1"],
    ["#268bd2", "#6c71c4", "#d33682", "#8fa114", "#e87674", "#bc9417", "#39a89f"], 6),
  preset("solarized-light", "Solarized Light", "light", ["#fdf6e3", "#eee8d5", "#fffbf0", "#ddd6c1", "#849191", "#073642", "#566c73"],
    ["#268bd2", "#6c71c4", "#d33682", "#606e00", "#c42d2a", "#846400", "#1e746d"], 6),
  // https://rosepinetheme.com/palette/
  preset("rose-pine", "Rosé Pine", "dark", ["#191724", "#1f1d2e", "#26233a", "#403d52", "#6e6a86", "#e0def4", "#908caa"],
    ["#ebbcba", "#31748f", "#c4a7e7", "#9ccfd8", "#eb6f92", "#f6c177", "#c4a7e7"], 12),
  preset("rose-pine-moon", "Rosé Pine Moon", "dark", ["#232136", "#2a273f", "#393552", "#44415a", "#6e6a86", "#e0def4", "#a3a0b8"],
    ["#ea9a97", "#3e8fb0", "#c4a7e7", "#9ccfd8", "#ed7f9e", "#f6c177", "#c4a7e7"], 12),
  preset("rose-pine-dawn", "Rosé Pine Dawn", "light", ["#faf4ed", "#f2e9e1", "#fffaf3", "#dfdad9", "#8f8a9b", "#575279", "#6a6781"],
    ["#c67874", "#286983", "#907aa9", "#417079", "#995468", "#8f6020", "#736287"], 12),
  // https://github.com/folke/tokyonight.nvim
  preset("tokyo-night", "Tokyo Night", "dark", ["#1a1b26", "#16161e", "#24283b", "#3b4261", "#5d658e", "#c0caf5", "#a9b1d6"],
    ["#7aa2f7", "#bb9af7", "#7dcfff", "#9ece6a", "#f7768e", "#e0af68", "#2ac3de"], 8),
  // https://github.com/sainnhe/everforest
  preset("everforest", "Everforest", "dark", ["#2d353b", "#232a2e", "#343f44", "#475258", "#7a8478", "#d3c6aa", "#9faba2"],
    ["#a7c080", "#7fbbb3", "#d699b6", "#83c092", "#e98f91", "#dbbc7f", "#7fbbb3"], 8),
  // https://github.com/rebelot/kanagawa.nvim
  preset("kanagawa", "Kanagawa", "dark", ["#1f1f28", "#16161d", "#2a2a37", "#363646", "#69697f", "#dcd7ba", "#c8c093"],
    ["#7e9cd8", "#957fb8", "#d27e99", "#98bb6c", "#e56b79", "#e6c384", "#7fb4ca"], 6),
  // https://github.com/atom/atom/tree/master/packages/one-dark-ui
  preset("one-dark", "One Dark", "dark", ["#282c34", "#21252b", "#2c313a", "#3e4451", "#707681", "#d7dae0", "#9da5b4"],
    ["#61afef", "#c678dd", "#56b6c2", "#98c379", "#e37981", "#e5c07b", "#56b6c2"], 6),
  // https://primer.style/foundations/primitives/color
  preset("github-dark", "GitHub Dark", "dark", ["#0d1117", "#010409", "#161b22", "#30363d", "#6e7681", "#e6edf3", "#9198a1"],
    ["#4493f8", "#ab7df8", "#db61a2", "#3fb950", "#f85149", "#d29922", "#58a6ff"], 6),
  preset("github-light", "GitHub Light", "light", ["#ffffff", "#f6f8fa", "#ffffff", "#d1d9e0", "#818b98", "#1f2328", "#59636e"],
    ["#0969da", "#8250df", "#bf3989", "#1a7f37", "#d1242f", "#9a6700", "#0969da"], 6),
  ...playfulThemes,
];

const storageKey = "vnx.chat:appearance";
const legacyKey = "vnx.chat:theme";
const legacyThemes = new Map([
  ["light", "light"], ["dark", "dark"], ["BurntWood", "dark"], ["Hacker", "dark"],
  ["PurpleDaydream", "dark"], ["BloodRed", "dark"],
]);
const maxNameLength = 40;
const hexColor = /^#[\da-f]{6}$/i;
const imageSource = /^(https?:\/\/|data:image\/)/i;
const maxImageLength = 3_000_000;
let session: Appearance | undefined;

function record(value: unknown): Record<string, unknown> | undefined {
  if (value && typeof value === "object" && !Array.isArray(value)) return value as Record<string, unknown>;
}

function integerInRange(value: unknown, min: number, max: number): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= min && value <= max;
}

export function parseTheme(value: unknown): Theme | undefined {
  const data = record(value);
  if (!data) return;
  const { scheme, radius, density, textSize } = data;
  const name = typeof data.name === "string" ? data.name.trim() : "";
  const palette = record(data.colors);
  if (!name || name.length > maxNameLength || !palette || (scheme !== "light" && scheme !== "dark")
    || !integerInRange(radius, 0, 24) || !integerInRange(textSize, 90, 130)
    || (density !== "compact" && density !== "comfortable" && density !== "spacious")) return;

  const colors = { ...defaultTheme.colors };
  for (const [key] of colorFields) {
    const color = palette[key];
    if (typeof color !== "string" || !hexColor.test(color)) return;
    colors[key] = color.toLowerCase();
  }
  const image = typeof data.image === "string" && imageSource.test(data.image) && data.image.length <= maxImageLength
    ? data.image : "";
  return { name, scheme, colors, radius, density, textSize, image };
}

const systemDark = browser ? new MediaQuery("(prefers-color-scheme: dark)", true) : undefined;
const defaultLightTheme = builtInThemes.find(({ id }) => id === "light")!;

/** Whether the device prefers dark mode. Reactive when read inside Svelte effects and deriveds. */
export function systemPrefersDark() {
  return systemDark?.current ?? true;
}

function themeById(appearance: Pick<Appearance, "custom">, id: string): SavedTheme | undefined {
  return builtInThemes.find((theme) => theme.id === id) ?? appearance.custom.find((theme) => theme.id === id);
}

/** The theme on screen: the device's light or dark pick when following the system, otherwise `active`. */
export function themeFor(appearance: Appearance): SavedTheme {
  if (!appearance.followSystem) return themeById(appearance, appearance.active) ?? defaultTheme;
  return systemPrefersDark()
    ? themeById(appearance, appearance.darkTheme) ?? defaultTheme
    : themeById(appearance, appearance.lightTheme) ?? defaultLightTheme;
}

/** Whether a theme is in use: the active theme, or either pick when following the system. */
export function themeSelected(appearance: Appearance, id: string) {
  return appearance.followSystem ? appearance.lightTheme === id || appearance.darkTheme === id : themeFor(appearance).id === id;
}

const systemDefaults = { followSystem: false, lightTheme: defaultLightTheme.id, darkTheme: defaultTheme.id };

export function parseAppearance(value: unknown): Appearance | undefined {
  const data = record(value);
  if (!data || typeof data.active !== "string" || !Array.isArray(data.custom)) return;
  const custom = new Map<string, SavedTheme>();
  for (const entry of data.custom) {
    const id = record(entry)?.id;
    const theme = parseTheme(entry);
    if (theme && typeof id === "string" && /^custom-[\da-f-]{36}$/.test(id)) custom.set(id, { ...theme, id });
  }
  const themes = { custom: [...custom.values()] };
  const known = (id: unknown, fallback: string) => typeof id === "string" && themeById(themes, id) ? id : fallback;
  return {
    ...themes,
    active: known(data.active, defaultTheme.id),
    glassmorphism: data.glassmorphism === true,
    glassIntensity: glassIntensity(data.glassIntensity),
    nativeTitleBar: data.nativeTitleBar === true,
    followSystem: data.followSystem === true,
    lightTheme: known(data.lightTheme, systemDefaults.lightTheme),
    darkTheme: known(data.darkTheme, systemDefaults.darkTheme),
  };
}

export function readAppearance(): Appearance {
  if (session) return session;
  if (browser) {
    try {
      const saved = localStorage.getItem(storageKey);
      if (saved) {
        const data = record(JSON.parse(saved));
        const appearance = data?.version === 1 && parseAppearance(data);
        if (appearance) return appearance;
      }
      return {
        active: legacyThemes.get(localStorage.getItem(legacyKey) ?? "") ?? defaultTheme.id,
        custom: [],
        glassmorphism: false,
        glassIntensity: glassIntensityRange.default,
        nativeTitleBar: false,
        ...systemDefaults,
      };
    } catch {
      // An unavailable or damaged preference store falls back to the default appearance.
    }
  }
  return {
    active: defaultTheme.id, custom: [], glassmorphism: false, glassIntensity: glassIntensityRange.default, nativeTitleBar: false, ...systemDefaults,
  };
}

function luminance(color: string) {
  const channels = [1, 3, 5].map((start) => {
    const srgb = Number.parseInt(color.slice(start, start + 2), 16) / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * channels[0]! + 0.7152 * channels[1]! + 0.0722 * channels[2]!;
}

export function contrast(first: string, second: string) {
  const [a, b] = [luminance(first), luminance(second)];
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

function blend(top: string, bottom: string, amount: number) {
  return "#" + [1, 3, 5].map((start) => {
    const channel = (color: string) => Number.parseInt(color.slice(start, start + 2), 16);
    return Math.round(channel(top) * amount + channel(bottom) * (1 - amount)).toString(16).padStart(2, "0");
  }).join("");
}

/** Muted text moved toward the main text colour until it keeps its contrast (up to 4.5:1) on a
    see-through panel over the brightest part of the glass backdrop. */
function glassMutedText({ colors }: Theme, intensity: number) {
  const panelOpacity = Number.parseInt(glassProperties(intensity)["--glass-panel-mix"]) / 100;
  // Mirrors --glass-backdrop in app.css (its oklab blend is approximated in sRGB).
  const glows = [[colors.primary, 0.3], [blend(colors.primary, colors.secondary, 0.6), 0.22], [colors.secondary, 0.16]] as const;
  const panels = glows.map(([glow, amount]) => blend(colors.panel, blend(glow, colors.background, amount), panelOpacity));
  const target = Math.min(4.5, contrast(colors.mutedText, colors.panel));
  for (let step = 0; step < 10; step++) {
    const candidate = blend(colors.text, colors.mutedText, step / 10);
    if (panels.every((panel) => contrast(candidate, panel) >= target)) return candidate;
  }
  return colors.text;
}

function onColor(color: string) {
  return luminance(color) > 0.179 ? "#000000" : "#ffffff";
}

function properties(theme: Theme) {
  const { colors, radius, density, textSize, scheme } = theme;
  const densityValues = { compact: [32, 10], comfortable: [36, 14], spacious: [44, 18] } as const;
  const [height, gap] = densityValues[density];
  return {
    "color-scheme": scheme,
    "--background": colors.background,
    "--theme-image": theme.image ? `url("${theme.image.replace(/["\\\n\r]/g, "")}")` : "none",
    "--foreground": colors.text,
    "--card": colors.surface,
    "--muted": colors.panel,
    "--muted-foreground": colors.mutedText,
    "--primary": colors.primary,
    "--primary-foreground": theme === defaultTheme ? colors.background : onColor(colors.primary),
    "--secondary": colors.secondary,
    "--secondary-foreground": onColor(colors.secondary),
    "--accent": colors.accent,
    "--accent-foreground": onColor(colors.accent),
    "--success": colors.success,
    "--destructive": colors.danger,
    "--warning": colors.warning,
    "--info": colors.info,
    "--border": colors.border,
    "--input": colors.input,
    "--radius": radius + "px",
    "--control-height": height + "px",
    "--ui-gap": gap + "px",
    "--text-scale": String(textSize / 100),
  };
}

export function themeStyle(theme: Theme) {
  return Object.entries(properties(theme)).map(([key, value]) => key + ":" + value).join(";");
}

export function applyAppearance(appearance: Appearance, theme: Theme = themeFor(appearance)) {
  const root = document.documentElement;
  root.classList.toggle("dark", theme.scheme === "dark");
  root.toggleAttribute("data-glass", appearance.glassmorphism);
  root.toggleAttribute("data-image", Boolean(theme.image));
  const glass = appearance.glassmorphism
    ? { ...glassProperties(appearance.glassIntensity), "--muted-foreground": glassMutedText(theme, appearance.glassIntensity) }
    : {};
  for (const [key, value] of Object.entries({ ...properties(theme), ...glass })) root.style.setProperty(key, value);
  if (!appearance.glassmorphism) for (const key of Object.keys(glassProperties(0))) root.style.removeProperty(key);

  applySystemBars(theme.scheme);

  const favicon = document.querySelector<HTMLLinkElement>("#app-favicon");
  if (favicon) {
    const tintedLogo = logo.replace("<svg ", `<svg style="--foreground:${theme.colors.text};--primary:${theme.colors.primary}" `);
    favicon.href = `data:image/svg+xml,${encodeURIComponent(tintedLogo)}`;
  }
}

export function saveAppearance(appearance: Appearance): boolean {
  session = appearance;
  applyAppearance(appearance);
  try {
    localStorage.setItem(storageKey, JSON.stringify({ version: 1, ...appearance }));
    return true;
  } catch {
    return false;
  }
}
