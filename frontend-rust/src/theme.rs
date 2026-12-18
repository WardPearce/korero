//! Themes and design tokens, ported from `frontend/src/lib/theme.ts` and `frontend/src/app.css`.
//!
//! The active theme lives in thread-local state (GPUI renders on one thread). Every colour and size
//! helper below reads it, so applying a theme and re-rendering restyles the whole app.

use std::cell::RefCell;
use std::sync::OnceLock;

use gpui::{point, px, rgb, BoxShadow, Hsla, Pixels, Rgba};

// ---------------------------------------------------------------------------------------------
// Theme data
// ---------------------------------------------------------------------------------------------

/// Indices into [`Theme::colors`], in the order of `colorFields` in theme.ts.
pub mod color {
    pub const BACKGROUND: usize = 0;
    pub const PANEL: usize = 1;
    pub const SURFACE: usize = 2;
    pub const TEXT: usize = 3;
    pub const MUTED_TEXT: usize = 4;
    pub const BORDER: usize = 5;
    pub const INPUT: usize = 6;
    pub const PRIMARY: usize = 7;
    pub const SECONDARY: usize = 8;
    pub const ACCENT: usize = 9;
    pub const SUCCESS: usize = 10;
    pub const DANGER: usize = 11;
    pub const WARNING: usize = 12;
    pub const INFO: usize = 13;
}

/// `(JSON key, label)` for each colour, in [`color`] index order.
pub const COLOR_FIELDS: [(&str, &str); 14] = [
    ("background", "Workspace"),
    ("panel", "Sidebars"),
    ("surface", "Cards and menus"),
    ("text", "Text"),
    ("mutedText", "Secondary text"),
    ("border", "Borders"),
    ("input", "Field borders"),
    ("primary", "Primary"),
    ("secondary", "Secondary"),
    ("accent", "Selection"),
    ("success", "Success"),
    ("danger", "Danger"),
    ("warning", "Warning"),
    ("info", "Info"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Compact,
    Comfortable,
    Spacious,
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Compact, Density::Comfortable, Density::Spacious];

    pub fn key(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Comfortable => "comfortable",
            Density::Spacious => "spacious",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => "Compact",
            Density::Comfortable => "Comfortable",
            Density::Spacious => "Spacious",
        }
    }

    pub fn from_key(key: &str) -> Option<Density> {
        Density::ALL.into_iter().find(|d| d.key() == key)
    }

    /// `[control height, UI gap]` from `properties()` in theme.ts.
    fn metrics(self) -> (f32, f32) {
        match self {
            Density::Compact => (32., 10.),
            Density::Comfortable => (36., 14.),
            Density::Spacious => (44., 18.),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    /// `0xRRGGBB` values, indexed by [`color`].
    pub colors: [u32; 14],
    /// Corner radius in px, 0 to 24.
    pub radius: u8,
    pub density: Density,
    /// Text size in percent, 90 to 130.
    pub text_size: u16,
}

pub const MAX_NAME_LENGTH: usize = 40;
pub const DEFAULT_ID: &str = "korero";
pub const DEFAULT_LIGHT_ID: &str = "light";

fn preset(id: &str, name: &str, dark: bool, surfaces: &[u32], swatches: [u32; 7], radius: u8) -> Theme {
    let (default_text, default_muted) = if dark { (0xf1f3fa, 0xadb7cb) } else { (0x222638, 0x505a6c) };
    let text = surfaces.get(5).copied().unwrap_or(default_text);
    let muted_text = surfaces.get(6).copied().unwrap_or(default_muted);
    let [primary, secondary, accent, success, danger, warning, info] = swatches;
    Theme {
        id: id.into(),
        name: name.into(),
        dark,
        colors: [
            surfaces[0], surfaces[1], surfaces[2], text, muted_text, surfaces[3], surfaces[4], primary, secondary, accent, success, danger,
            warning, info,
        ],
        radius,
        density: Density::Comfortable,
        text_size: 100,
    }
}

const DARK_SWATCHES: [u32; 7] = [0xa2bbff, 0x9a95b7, 0xbba7ef, 0x6fd5a0, 0xff929b, 0xf6bf74, 0x83d3ee];
const LIGHT_SWATCHES: [u32; 7] = [0x365ec0, 0x625a77, 0x7541af, 0x217443, 0xb73251, 0x87540a, 0x1c6585];

/// IDs of the "Playful" filter's themes.
pub const PLAYFUL: [&str; 15] = [
    "arcade", "bubblegum", "terminal", "peach-soda", "vaporwave", "matcha-mochi", "cherry-cola", "cotton-candy", "campfire",
    "lemon-sorbet", "nebula", "mint-chip", "pixel-party", "pool-party", "blacklight",
];

/// Every built-in theme, in the same order as `builtInThemes` in theme.ts.
pub fn built_in() -> &'static [Theme] {
    static THEMES: OnceLock<Vec<Theme>> = OnceLock::new();
    THEMES.get_or_init(|| {
        vec![
            preset("korero", "Kōrero", true, &[0x0b1116, 0x111c22, 0x19262e, 0x253640, 0x66808e, 0xeef5f7, 0xa6b8c2],
                [0x5fe3c8, 0x86bddb, 0xefc56b, 0x74d69b, 0xff8f96, 0xf7a462, 0x7fcdf0], 10),
            preset("dark", "Dark", true, &[0x15171d, 0x1b1e26, 0x20242e, 0x363e50, 0x606e86], DARK_SWATCHES, 10),
            preset("light", "Light", false, &[0xf8faff, 0xeef1f8, 0xffffff, 0xd5dbe8, 0x7e899e], LIGHT_SWATCHES, 10),
            preset("catppuccin-latte", "Catppuccin Latte", false, &[0xeff1f5, 0xdce0e8, 0xe6e9ef, 0xbcc0cc, 0x6c6f85, 0x4c4f69, 0x5c5f77],
                [0x8839ef, 0x1e66f5, 0x179299, 0x2b701d, 0xc60e35, 0x875310, 0x1853c9], 10),
            preset("catppuccin-frappe", "Catppuccin Frappé", true, &[0x303446, 0x292c3c, 0x414559, 0x51576d, 0x949cbb, 0xc6d0f5, 0xb5bfe2],
                [0xca9ee6, 0xbabbf1, 0x81c8be, 0xa6d189, 0xe78284, 0xe5c890, 0x8caaee], 10),
            preset("catppuccin-macchiato", "Catppuccin Macchiato", true, &[0x24273a, 0x1e2030, 0x363a4f, 0x494d64, 0x939ab7, 0xcad3f5, 0xb8c0e0],
                [0xc6a0f6, 0xb7bdf8, 0x8bd5ca, 0xa6da95, 0xed8796, 0xeed49f, 0x8aadf4], 10),
            preset("catppuccin-mocha", "Catppuccin Mocha", true, &[0x1e1e2e, 0x181825, 0x313244, 0x45475a, 0x9399b2, 0xcdd6f4, 0xbac2de],
                [0xcba6f7, 0xb4befe, 0x94e2d5, 0xa6e3a1, 0xf38ba8, 0xf9e2af, 0x89b4fa], 10),
            preset("corporate", "Corporate", false, &[0xfafbfd, 0xeff2f6, 0xffffff, 0xd4dbe5, 0x7c8799],
                [0x397bf4, 0x6e7284, 0xc43179, 0x477800, 0xca3150, 0x856000, 0x00796f], 6),
            preset("cupcake", "Cupcake", false, &[0xfff9f4, 0xf6eae5, 0xfffdfa, 0xe4d1cf, 0x8d7580],
                [0x007f78, 0xad5a0a, 0x874cc1, 0x207a40, 0xbf3549, 0x9d5800, 0x236e8c], 16),
            preset("cyberpunk", "Cyberpunk", true, &[0x19171d, 0x211d29, 0x272230, 0x494052, 0x786985],
                [0xc1eb36, 0xad7aff, 0xff76d2, 0x80ca79, 0xff7b82, 0xffad56, 0x63c8ff], 4),
            preset("dim", "Dim", true, &[0x222934, 0x292f3a, 0x303744, 0x465062, 0x71819a],
                [0x7baaff, 0xa996ce, 0xf18bd9, 0x75ca95, 0xff8b87, 0xffc37d, 0x70cfff], 10),
            preset("dracula", "Dracula", true, &[0x282a36, 0x21222c, 0x343746, 0x44475a, 0x6272a4, 0xf8f8f2, 0xb6bad0],
                [0xbd93f9, 0xff79c6, 0x8be9fd, 0x50fa7b, 0xff7575, 0xffb86c, 0x8be9fd], 12),
            preset("ghibli", "Ghibli", false, &[0xf7eedb, 0xeee3ca, 0xfff8e9, 0xd4c6a7, 0x8b7957],
                [0x586c26, 0x526179, 0x008073, 0x4c741a, 0xbc3740, 0x8e5e00, 0x285faa], 13),
            preset("midnight", "Midnight", true, &[0x0e1627, 0x131d34, 0x192743, 0x34466b, 0x657ca7],
                [0x94afff, 0xbaa5fc, 0x8ea5ee, 0x73d9b8, 0xff9caa, 0xf2c377, 0x71ccf8], 12),
            preset("forest", "Forest", true, &[0x151e19, 0x1b2921, 0x233329, 0x3c5347, 0x648579],
                [0x8bdb9d, 0xc5bd7c, 0xa0d1bd, 0x8be1ad, 0xff9a91, 0xedcb83, 0x8bd3cf], 8),
            preset("sandstone", "Sandstone", false, &[0xf8f0e5, 0xeee0d2, 0xfff8ef, 0xd8c6b6, 0x937c6e],
                [0x945031, 0x71596e, 0x995141, 0x496b33, 0xae373d, 0x855400, 0x386782], 8),
            preset("nord", "Nord", true, &[0x2e3440, 0x2a2f3a, 0x3b4252, 0x4c566a, 0x717d94, 0xeceff4, 0xd8dee9],
                [0x88c0d0, 0x81a1c1, 0xb48ead, 0xa3be8c, 0xd89fa4, 0xebcb8b, 0x8fbcbb], 10),
            preset("lavender", "Lavender", false, &[0xf9f6ff, 0xeee8fa, 0xfffcff, 0xd9ccec, 0x8872a5],
                [0x6c48ad, 0x985488, 0x515bbb, 0x327649, 0xac3a66, 0x88530d, 0x256e97], 18),
            preset("ocean", "Ocean", true, &[0x111e2a, 0x162734, 0x1e3141, 0x374f62, 0x608197],
                [0x74daeb, 0x82b1f6, 0x8dcddf, 0x70d4af, 0xff909a, 0xf8c479, 0x7ec6ff], 12),
            preset("high-contrast", "High Contrast", true, &[0x000000, 0x121212, 0x181818, 0x828282, 0xb0b0b0],
                [0xfefe56, 0xffffff, 0x97c9ff, 0x87fc9d, 0xffa6ab, 0xffd67b, 0x9adfff], 2),
            preset("paper", "Paper", false, &[0xfbfaf6, 0xefede4, 0xffffff, 0xd5d2c7, 0x817e73],
                [0x435573, 0x636775, 0x5d4a6e, 0x32652e, 0xa1323b, 0x81550d, 0x216380], 3),
            preset("oled", "OLED", true, &[0x000000, 0x0a0a10, 0x13131a, 0x333343, 0x696983, 0xf1effa, 0xb5b3c9],
                [0xc0c0ff, 0xa7a3bd, 0xc2aaf9, 0x8bddac, 0xff99a5, 0xf8cd8c, 0x90d4ee], 8),
            preset("rosewood", "Rosewood", true, &[0x21171c, 0x2a1e25, 0x352732, 0x554050, 0x907086, 0xfaf0f6, 0xcab6c4],
                [0xe9add1, 0xb4a6da, 0xecb2a6, 0xa0d9b2, 0xff92a2, 0xf1c481, 0x9fcce8], 12),
            preset("mist", "Mist", false, &[0xedf4fa, 0xdfeaf3, 0xf8fbfe, 0xc1d2df, 0x738595, 0x25394a, 0x4e6173],
                [0x315c8f, 0x57647f, 0x376b80, 0x31734c, 0xab3d59, 0x815919, 0x26538a], 12),
            preset("espresso", "Espresso", true, &[0x1b1512, 0x26201b, 0x302720, 0x4b3b32, 0x917562, 0xfaeee4, 0xc9b7a9],
                [0xe7b387, 0xc0a0aa, 0xdeb98a, 0xa7d298, 0xff9e94, 0xf3d18a, 0x98c8db], 8),
            preset("terracotta", "Terracotta", false, &[0xf8ede5, 0xeedbcf, 0xfff8f1, 0xd7b8a6, 0xa37b68, 0x452e26, 0x6e5046],
                [0x9b472f, 0x785876, 0x9d4b46, 0x4e6f38, 0xb72d45, 0x875618, 0x2f6385], 10),
            preset("high-contrast-light", "High Contrast Light", false, &[0xffffff, 0xf0f0f0, 0xffffff, 0x5c5c5c, 0x3d3d3d, 0x000000, 0x2b2b2b],
                [0x0033b8, 0x3a3a3a, 0x7a0099, 0x00661c, 0xb00000, 0x704400, 0x00577f], 2),
            preset("colorblind-dark", "Color-blind Safe Dark", true, &[0x16181d, 0x1c1f26, 0x232731, 0x3a4050, 0x687189, 0xf1f3f8, 0xb0b8c8],
                [0xd48ab5, 0x9aa3b8, 0xe69f00, 0x56b4e9, 0xff7d3b, 0xf0e442, 0xc9a7dc], 10),
            preset("colorblind-light", "Color-blind Safe Light", false, &[0xf8f9fb, 0xeceff4, 0xffffff, 0xd3d8e2, 0x7b8496, 0x1d2230, 0x4c5466],
                [0xa3437a, 0x5d6475, 0x9a5a00, 0x0063a3, 0xb44c00, 0x7a5d00, 0x6b4f9e], 10),
            preset("night-shift", "Night Shift", true, &[0x1a1410, 0x14100c, 0x221a14, 0x3d2f22, 0x7a6248, 0xf5d9b0, 0xc9a77c],
                [0xf2a65a, 0xc98a6b, 0xe0b061, 0xb5c26a, 0xff8a6b, 0xf5c56b, 0xd9b38c], 8),
            preset("graphite", "Graphite", true, &[0x161616, 0x1c1c1c, 0x232323, 0x3a3a3a, 0x6b6b6b, 0xededed, 0xa8a8a8],
                [0xe4e4e7, 0xa1a1aa, 0xd4d4d8, 0x8fc79b, 0xf29b9b, 0xe6c98a, 0x9fc0e0], 6),
            preset("gruvbox-dark", "Gruvbox Dark", true, &[0x282828, 0x1d2021, 0x3c3836, 0x504945, 0x7c6f64, 0xebdbb2, 0xbdae93],
                [0xfe8019, 0x83a598, 0xd3869b, 0xb8bb26, 0xfc7c6d, 0xfabd2f, 0x8ec07c], 4),
            preset("gruvbox-light", "Gruvbox Light", false, &[0xfbf1c7, 0xebdbb2, 0xf9f5d7, 0xd5c4a1, 0x968875, 0x3c3836, 0x665c54],
                [0xaf3a03, 0x076678, 0x8f3f71, 0x67630c, 0x9d0006, 0x86570f, 0x396b4d], 4),
            preset("solarized-dark", "Solarized Dark", true, &[0x002b36, 0x00212b, 0x073642, 0x0f4757, 0x5f747b, 0xeee8d5, 0x93a1a1],
                [0x268bd2, 0x6c71c4, 0xd33682, 0x8fa114, 0xe87674, 0xbc9417, 0x39a89f], 6),
            preset("solarized-light", "Solarized Light", false, &[0xfdf6e3, 0xeee8d5, 0xfffbf0, 0xddd6c1, 0x849191, 0x073642, 0x566c73],
                [0x268bd2, 0x6c71c4, 0xd33682, 0x606e00, 0xc42d2a, 0x846400, 0x1e746d], 6),
            preset("rose-pine", "Rosé Pine", true, &[0x191724, 0x1f1d2e, 0x26233a, 0x403d52, 0x6e6a86, 0xe0def4, 0x908caa],
                [0xebbcba, 0x31748f, 0xc4a7e7, 0x9ccfd8, 0xeb6f92, 0xf6c177, 0xc4a7e7], 12),
            preset("rose-pine-moon", "Rosé Pine Moon", true, &[0x232136, 0x2a273f, 0x393552, 0x44415a, 0x6e6a86, 0xe0def4, 0xa3a0b8],
                [0xea9a97, 0x3e8fb0, 0xc4a7e7, 0x9ccfd8, 0xed7f9e, 0xf6c177, 0xc4a7e7], 12),
            preset("rose-pine-dawn", "Rosé Pine Dawn", false, &[0xfaf4ed, 0xf2e9e1, 0xfffaf3, 0xdfdad9, 0x8f8a9b, 0x575279, 0x6a6781],
                [0xc67874, 0x286983, 0x907aa9, 0x417079, 0x995468, 0x8f6020, 0x736287], 12),
            preset("tokyo-night", "Tokyo Night", true, &[0x1a1b26, 0x16161e, 0x24283b, 0x3b4261, 0x5d658e, 0xc0caf5, 0xa9b1d6],
                [0x7aa2f7, 0xbb9af7, 0x7dcfff, 0x9ece6a, 0xf7768e, 0xe0af68, 0x2ac3de], 8),
            preset("everforest", "Everforest", true, &[0x2d353b, 0x232a2e, 0x343f44, 0x475258, 0x7a8478, 0xd3c6aa, 0x9faba2],
                [0xa7c080, 0x7fbbb3, 0xd699b6, 0x83c092, 0xe98f91, 0xdbbc7f, 0x7fbbb3], 8),
            preset("kanagawa", "Kanagawa", true, &[0x1f1f28, 0x16161d, 0x2a2a37, 0x363646, 0x69697f, 0xdcd7ba, 0xc8c093],
                [0x7e9cd8, 0x957fb8, 0xd27e99, 0x98bb6c, 0xe56b79, 0xe6c384, 0x7fb4ca], 6),
            preset("one-dark", "One Dark", true, &[0x282c34, 0x21252b, 0x2c313a, 0x3e4451, 0x707681, 0xd7dae0, 0x9da5b4],
                [0x61afef, 0xc678dd, 0x56b6c2, 0x98c379, 0xe37981, 0xe5c07b, 0x56b6c2], 6),
            preset("github-dark", "GitHub Dark", true, &[0x0d1117, 0x010409, 0x161b22, 0x30363d, 0x6e7681, 0xe6edf3, 0x9198a1],
                [0x4493f8, 0xab7df8, 0xdb61a2, 0x3fb950, 0xf85149, 0xd29922, 0x58a6ff], 6),
            preset("github-light", "GitHub Light", false, &[0xffffff, 0xf6f8fa, 0xffffff, 0xd1d9e0, 0x818b98, 0x1f2328, 0x59636e],
                [0x0969da, 0x8250df, 0xbf3989, 0x1a7f37, 0xd1242f, 0x9a6700, 0x0969da], 6),
            // Playful themes.
            preset("arcade", "Arcade", true, &[0x100d21, 0x1a1232, 0x241745, 0x44316a, 0x8062a8, 0xfff2ff, 0xcdbbe3],
                [0xff76d8, 0x6eecff, 0xbc95ff, 0x83f7a6, 0xff8a9f, 0xffe175, 0x79ccff], 4),
            preset("bubblegum", "Bubblegum", false, &[0xfff0f7, 0xf8deed, 0xfff9fc, 0xe3b6cd, 0xa3688c, 0x43253e, 0x724561],
                [0xa21564, 0x7043a3, 0xb52b67, 0x25754f, 0xae2743, 0x92550a, 0x275e9e], 20),
            preset("terminal", "Terminal", true, &[0x0a100b, 0x101a12, 0x152319, 0x31533a, 0x56835e, 0xd2f6d5, 0x93bc98],
                [0x88ff9a, 0x55cabe, 0xb6e779, 0x82ffa2, 0xffa58a, 0xf2ce72, 0x93dcff], 0),
            preset("peach-soda", "Peach Soda", false, &[0xfff2e9, 0xf9e0d3, 0xfff9f4, 0xebc6b6, 0xa47261, 0x482c2b, 0x785044],
                [0xad4231, 0x89496e, 0xab4a19, 0x327443, 0xb83148, 0x865514, 0x286989], 18),
            preset("vaporwave", "Vaporwave", true, &[0x211133, 0x2c1944, 0x362256, 0x5a4180, 0x997ab8, 0xfff1fb, 0xd5badf],
                [0xff9fdf, 0x8bece8, 0xb8a5ff, 0x9de5b6, 0xff9ac4, 0xffc889, 0x87d6ff], 14),
            preset("matcha-mochi", "Matcha Mochi", false, &[0xf5f7e7, 0xe8edce, 0xfcfcf1, 0xcdd6a8, 0x778453, 0x303a20, 0x535f3b],
                [0x456126, 0x74543b, 0x5e6d24, 0x297342, 0xab3e49, 0x85590c, 0x266d77], 16),
            preset("cherry-cola", "Cherry Cola", true, &[0x210f17, 0x2c1720, 0x371d29, 0x583444, 0xa56883, 0xfff0f2, 0xd6abb7],
                [0xff9dad, 0xdb91be, 0xfaac8d, 0x91daa9, 0xff8899, 0xf8c783, 0x96c7ee], 10),
            preset("cotton-candy", "Cotton Candy", false, &[0xf3efff, 0xe8ddfa, 0xfff8ff, 0xd7c3eb, 0x9176a9, 0x37254e, 0x65517c],
                [0x7744b3, 0xa03778, 0x375bb9, 0x247447, 0xb23264, 0x865615, 0x246987], 24),
            preset("campfire", "Campfire", true, &[0x201713, 0x2d2119, 0x38291f, 0x554034, 0x9b7256, 0xfff1df, 0xd5b79c],
                [0xffb67d, 0xdd8988, 0xffd186, 0xa8cb8a, 0xff9c8d, 0xffe076, 0x9bd0e8], 9),
            preset("lemon-sorbet", "Lemon Sorbet", false, &[0xfff8db, 0xf8edbe, 0xfffbed, 0xe1d18f, 0x8e8050, 0x38321e, 0x61583a],
                [0x816000, 0x5d638a, 0x6c7020, 0x3d712a, 0xad383c, 0x895006, 0x265e81], 18),
            preset("nebula", "Nebula", true, &[0x0e1026, 0x151936, 0x201f44, 0x3b4270, 0x7285bc, 0xf2f0ff, 0xbdc0e6],
                [0xa7a3ff, 0x8be2e8, 0xe6a2ff, 0x85deba, 0xffa1ba, 0xffcf96, 0x90bfff], 14),
            preset("mint-chip", "Mint Chip", false, &[0xeaf9f3, 0xd8f0e5, 0xf6fffb, 0xabd7c4, 0x588674, 0x273c34, 0x466255],
                [0x1f6d54, 0x73503b, 0x176e70, 0x267346, 0xa73555, 0x895218, 0x2c617d], 15),
            preset("pixel-party", "Pixel Party", true, &[0x1a1929, 0x24233b, 0x2c2c48, 0x48496a, 0x7c83a6, 0xfff4f2, 0xc8bbd8],
                [0xffac70, 0x9fe791, 0x9aafff, 0x80e0ad, 0xff9a98, 0xffe16a, 0x90e7ff], 2),
            preset("pool-party", "Pool Party", false, &[0xe8f9fc, 0xd0edf5, 0xf5fdff, 0xa5d6e2, 0x588599, 0x1d3846, 0x416276],
                [0x12658b, 0x8f376a, 0x226e77, 0x2c7448, 0xaf344d, 0x865514, 0x2453a0], 20),
            preset("blacklight", "Blacklight", true, &[0x160d22, 0x20122f, 0x2c1941, 0x4d346b, 0x8864a6, 0xfaefff, 0xceafd9],
                [0xb3f66c, 0xc29aff, 0xf7a0ed, 0x83f4ac, 0xff91ae, 0xffd383, 0x86e1ff], 6),
        ]
    })
}

pub fn default_theme() -> &'static Theme {
    &built_in()[0]
}

pub fn built_in_by_id(id: &str) -> Option<&'static Theme> {
    built_in().iter().find(|theme| theme.id == id)
}

// ---------------------------------------------------------------------------------------------
// Colour maths (sRGB, as in theme.ts)
// ---------------------------------------------------------------------------------------------

pub fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

pub fn format_hex(color: u32) -> String {
    format!("#{color:06x}")
}

fn channels(color: u32) -> [f32; 3] {
    [(color >> 16) & 0xff, (color >> 8) & 0xff, color & 0xff].map(|c| c as f32)
}

/// `blend(top, bottom, amount)` from theme.ts.
pub fn blend(top: u32, bottom: u32, amount: f32) -> u32 {
    let (a, b) = (channels(top), channels(bottom));
    let mixed = [0, 1, 2].map(|i| (a[i] * amount + b[i] * (1. - amount)).round().clamp(0., 255.) as u32);
    (mixed[0] << 16) | (mixed[1] << 8) | mixed[2]
}

fn luminance(color: u32) -> f32 {
    let [r, g, b] = channels(color).map(|c| {
        let srgb = c / 255.;
        if srgb <= 0.04045 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio between two colours.
pub fn contrast(first: u32, second: u32) -> f32 {
    let (a, b) = (luminance(first), luminance(second));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn on_color(color: u32) -> u32 {
    if luminance(color) > 0.179 { 0x000000 } else { 0xffffff }
}

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

/// `color-mix(in srgb, a <amount>, b)`: `amount` is the share of `a`. Alpha mixes too.
pub fn mix(a: Hsla, amount: f32, b: Hsla) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let t = amount.clamp(0., 1.);
    Rgba { r: a.r * t + b.r * (1. - t), g: a.g * t + b.g * (1. - t), b: a.b * t + b.b * (1. - t), a: a.a * t + b.a * (1. - t) }.into()
}

/// Black at the given opacity (shadows and dialog backdrops).
pub fn black(alpha: f32) -> Hsla {
    gpui::black().opacity(alpha)
}

/// A colour from a raw `0xRRGGBB` value, for theme previews and swatches.
pub fn swatch(color: u32) -> Hsla {
    hsla(color)
}

// ---------------------------------------------------------------------------------------------
// The active theme
// ---------------------------------------------------------------------------------------------

pub const GLASS_MIN: u8 = 10;
pub const GLASS_MAX: u8 = 100;
pub const GLASS_DEFAULT: u8 = 60;

/// Frosted-glass surface opacities, from `glassProperties()` in theme.ts.
#[derive(Clone, Copy)]
struct Glass {
    panel: f32,
    card: f32,
    field: f32,
    overlay: f32,
}

impl Glass {
    fn new(intensity: u8) -> Glass {
        let strength = (intensity.clamp(GLASS_MIN, GLASS_MAX) - GLASS_MIN) as f32 / (GLASS_MAX - GLASS_MIN) as f32;
        let mix = |opaque: f32, clear: f32| (opaque - (opaque - clear) * strength).round() / 100.;
        Glass { panel: mix(84., 46.), card: mix(88., 54.), field: mix(82., 44.), overlay: mix(90., 66.) }
    }
}

#[derive(Clone, Copy)]
struct Active {
    colors: [u32; 14],
    primary_foreground: u32,
    muted_foreground: u32,
    radius: f32,
    control_height: f32,
    gap: f32,
    scale: f32,
    glass: Option<Glass>,
}

impl Active {
    fn new(theme: &Theme, glass: Option<u8>) -> Active {
        let (control_height, gap) = theme.density.metrics();
        let colors = theme.colors;
        // The default theme keeps its signature dark text on the primary colour.
        let primary_foreground =
            if colors == default_theme().colors { colors[color::BACKGROUND] } else { on_color(colors[color::PRIMARY]) };
        let muted_foreground = match glass {
            Some(intensity) => glass_muted_text(&colors, intensity),
            None => colors[color::MUTED_TEXT],
        };
        Active {
            colors,
            primary_foreground,
            muted_foreground,
            radius: theme.radius as f32,
            control_height,
            gap,
            scale: theme.text_size as f32 / 100.,
            glass: glass.map(Glass::new),
        }
    }
}

/// Muted text moved toward the main text colour until it keeps its contrast on a see-through
/// panel over the brightest part of the glass backdrop (`glassMutedText` in theme.ts).
fn glass_muted_text(colors: &[u32; 14], intensity: u8) -> u32 {
    use color::*;
    let panel_opacity = Glass::new(intensity).panel;
    let glows = [(colors[PRIMARY], 0.3), (blend(colors[PRIMARY], colors[SECONDARY], 0.6), 0.22), (colors[SECONDARY], 0.16)];
    let panels = glows.map(|(glow, amount)| blend(colors[PANEL], blend(glow, colors[BACKGROUND], amount), panel_opacity));
    let target = contrast(colors[MUTED_TEXT], colors[PANEL]).min(4.5);
    (0..10)
        .map(|step| blend(colors[TEXT], colors[MUTED_TEXT], step as f32 / 10.))
        .find(|candidate| panels.iter().all(|panel| contrast(*candidate, *panel) >= target))
        .unwrap_or(colors[TEXT])
}

thread_local! {
    static ACTIVE: RefCell<Active> = RefCell::new(Active::new(default_theme(), None));
}

/// Make `theme` the one every helper below reads. `glass` is the frosted-glass strength, if on.
pub fn apply(theme: &Theme, glass: Option<u8>) {
    ACTIVE.with(|active| *active.borrow_mut() = Active::new(theme, glass));
}

fn active() -> Active {
    ACTIVE.with(|active| *active.borrow())
}

fn c(index: usize) -> Hsla {
    hsla(active().colors[index])
}

fn glass_layer(index: usize, pick: fn(Glass) -> f32) -> Hsla {
    let active = active();
    let color = hsla(active.colors[index]);
    match active.glass {
        Some(glass) => color.opacity(pick(glass)),
        None => color,
    }
}

/// Whether frosted glass is on.
pub fn glass_enabled() -> bool {
    active().glass.is_some()
}

/// `--background`: the page, inputs and outline buttons.
pub fn background() -> Hsla { c(color::BACKGROUND) }
/// `--glass-field-base`: server tiles and the contact list in the rail.
pub fn field() -> Hsla { glass_layer(color::BACKGROUND, |g| g.field) }
pub fn foreground() -> Hsla { c(color::TEXT) }
/// `--card`, translucent under frosted glass.
pub fn card() -> Hsla { glass_layer(color::SURFACE, |g| g.card) }
/// `--popover`: dialogs.
pub fn popover() -> Hsla { glass_layer(color::SURFACE, |g| g.overlay) }
/// `--muted`: sidebars, translucent under frosted glass.
pub fn muted() -> Hsla { glass_layer(color::PANEL, |g| g.panel) }
pub fn muted_foreground() -> Hsla { hsla(active().muted_foreground) }
pub fn primary() -> Hsla { c(color::PRIMARY) }
pub fn primary_foreground() -> Hsla { hsla(active().primary_foreground) }
pub fn secondary() -> Hsla { c(color::SECONDARY) }
pub fn secondary_foreground() -> Hsla { hsla(on_color(active().colors[color::SECONDARY])) }
pub fn accent() -> Hsla { c(color::ACCENT) }
pub fn success() -> Hsla { c(color::SUCCESS) }
pub fn destructive() -> Hsla { c(color::DANGER) }
pub fn warning() -> Hsla { c(color::WARNING) }
pub fn info() -> Hsla { c(color::INFO) }
pub fn border() -> Hsla { c(color::BORDER) }
pub fn input() -> Hsla { c(color::INPUT) }

/// `--control-hover`: card mixed with text, or a text-tinted wash under frosted glass.
pub fn control_hover() -> Hsla {
    if glass_enabled() { foreground().opacity(0.09) } else { mix(c(color::SURFACE), 0.92, foreground()) }
}
/// `--control-selected: color-mix(in srgb, var(--primary) 14%, var(--muted))`
pub fn control_selected() -> Hsla { mix(primary(), 0.14, c(color::PANEL)) }
/// Channel row border: `color-mix(in srgb, var(--border) 85%, var(--foreground))`
pub fn channel_border() -> Hsla { mix(border(), 0.85, foreground()) }
/// Tree guide lines: `color-mix(in srgb, var(--border) 72%, var(--foreground))`
pub fn guide() -> Hsla { mix(border(), 0.72, foreground()) }

// Radii: `--radius` and its derived steps.
pub fn radius_sm() -> Pixels { px(active().radius * 0.6) }
pub fn radius_md() -> Pixels { px(active().radius * 0.8) }
pub fn radius_lg() -> Pixels { px(active().radius) }
pub fn radius_xl() -> Pixels { px(active().radius * 1.4) }

// Density.
pub fn ui_gap() -> Pixels { px(active().gap) }
pub fn control_height() -> Pixels { px(active().control_height) }

// Type scale, multiplied by the theme's text size.
fn scaled(size: f32) -> Pixels { px(size * active().scale) }
pub fn text_body() -> Pixels { scaled(15.) }
pub fn text_small() -> Pixels { scaled(14.) }
pub fn text_caption() -> Pixels { scaled(12.) }
pub fn text_title() -> Pixels { scaled(16.) }
pub fn text_heading() -> Pixels { scaled(20.) }
pub fn line_height() -> Pixels { scaled(22.) }

pub const FONT_FAMILY: &str = "Inter";
pub const MONO_FAMILY: &str = "monospace";

/// The spacing scale (px). Layout gaps and padding use these instead of ad hoc numbers; the
/// density-dependent `ui_gap` is for page and card padding.
pub mod space {
    use gpui::{px, Pixels};
    /// 2px: hairline gaps, such as between stacked labels.
    pub const XXS: Pixels = px(2.);
    /// 4px: icon-to-icon gaps, field label to control.
    pub const XS: Pixels = px(4.);
    /// 6px: compact rows and toolbar gaps.
    pub const SM: Pixels = px(6.);
    /// 8px: the default gap inside controls and rows.
    pub const MD: Pixels = px(8.);
    /// 10px: horizontal control padding.
    pub const CONTROL_X: Pixels = px(10.);
    /// 12px: gaps between form fields and around pane content.
    pub const LG: Pixels = px(12.);
    /// 16px: dialog padding and section spacing.
    pub const XL: Pixels = px(16.);
    /// 20px: gaps between rail sections.
    pub const XXL: Pixels = px(20.);
}

/// Fixed control sizes (px).
pub mod sizes {
    use gpui::{px, Pixels};
    /// Small buttons.
    pub const CONTROL_SMALL: Pixels = px(28.);
    /// Checkbox square.
    pub const CHECKBOX: Pixels = px(18.);
    /// `.heading-icon` tile.
    pub const HEADING_ICON: Pixels = px(34.);
    /// `.workspace-header` minimum height.
    pub const HEADER_HEIGHT: Pixels = px(70.);
    /// Rows in the rail, channel tree and settings navigation.
    pub const ROW_HEIGHT: Pixels = px(44.);
    /// Dialog width.
    pub const DIALOG_WIDTH: Pixels = px(512.);
    /// Menu and dropdown maximum height.
    pub const MENU_MAX_HEIGHT: Pixels = px(320.);
}

/// `--shadow-raised: 0 1px 2px rgb(0 0 0 / 6%)`
pub fn shadow_raised() -> Vec<BoxShadow> {
    vec![BoxShadow { color: black(0.06), offset: point(px(0.), px(1.)), blur_radius: px(2.), spread_radius: px(0.), inset: false }]
}

/// `--shadow-floating: 0 10px 20px rgb(0 0 0 / 15%)`
pub fn shadow_floating() -> Vec<BoxShadow> {
    vec![BoxShadow { color: black(0.35), offset: point(px(0.), px(10.)), blur_radius: px(20.), spread_radius: px(0.), inset: false }]
}

/// `inset 3px 0 var(--primary)` can't be expressed as a GPUI shadow, so selected rows draw a
/// left accent bar instead; this is its width.
pub const ACCENT_BAR: Pixels = px(3.);
