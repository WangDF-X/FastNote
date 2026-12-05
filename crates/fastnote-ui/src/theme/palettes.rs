//! THEME-01 §4–§5：七套主题 × 双模式的正式生产色板。
//!
//! 色值只在此处维护；Slint 组件通过 `ShellPalette` 消费解析后的令牌，
//! 业务组件不得再写主题 HEX。

use fastnote_core::ThemeId;
use slint::Color;

/// 一套主题在单一明暗模式下的 16 个基础角色（HEX，不含 `#`）。
pub(super) struct PaletteHex {
    pub primary: &'static str,
    pub on_primary: &'static str,
    pub primary_hover: &'static str,
    pub primary_container: &'static str,
    pub on_primary_container: &'static str,
    pub secondary: &'static str,
    pub secondary_container: &'static str,
    pub on_secondary_container: &'static str,
    pub background: &'static str,
    pub surface: &'static str,
    pub surface_alt: &'static str,
    pub surface_hover: &'static str,
    pub text: &'static str,
    pub text_muted: &'static str,
    pub border: &'static str,
    pub divider: &'static str,
}

/// 解析后的基础色板。
pub(super) struct ThemePalette {
    pub primary: Color,
    pub on_primary: Color,
    pub primary_hover: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub background: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub surface_hover: Color,
    pub text: Color,
    pub text_muted: Color,
    pub border: Color,
    pub divider: Color,
}

/// 全局业务语义色，不随 `ThemeId` 变化，只随明暗模式切换。
pub(super) struct SemanticPalette {
    pub success: Color,
    pub on_success: Color,
    pub success_container: Color,
    pub warning: Color,
    pub on_warning: Color,
    pub warning_container: Color,
    pub danger: Color,
    pub on_danger: Color,
    pub danger_container: Color,
}

/// 固定扩展令牌；仅 `primary_text` 随主题风格变化。
pub(super) struct ThemeExtensions {
    pub primary_text: Color,
    pub window_border: Color,
    pub overlay: Color,
    pub shadow: Color,
    pub task_todo: Color,
    pub task_progress: Color,
    pub task_done: Color,
    pub task_overdue: Color,
}

/// 供 UI 投影的完整解析结果。
pub(super) struct ResolvedPalette {
    pub palette: ThemePalette,
    pub semantic: SemanticPalette,
    pub extensions: ThemeExtensions,
}

pub(super) fn hex(id: ThemeId, dark: bool) -> &'static PaletteHex {
    match (id, dark) {
        (ThemeId::Mint, false) => &MINT_LIGHT,
        (ThemeId::Mint, true) => &MINT_DARK,
        (ThemeId::Navy, false) => &NAVY_LIGHT,
        (ThemeId::Navy, true) => &NAVY_DARK,
        (ThemeId::Amber, false) => &AMBER_LIGHT,
        (ThemeId::Amber, true) => &AMBER_DARK,
        (ThemeId::Coral, false) => &CORAL_LIGHT,
        (ThemeId::Coral, true) => &CORAL_DARK,
        (ThemeId::Violet, false) => &VIOLET_LIGHT,
        (ThemeId::Violet, true) => &VIOLET_DARK,
        (ThemeId::Graphite, false) => &GRAPHITE_LIGHT,
        (ThemeId::Graphite, true) => &GRAPHITE_DARK,
        (ThemeId::ClassicBlue, false) => &CLASSIC_BLUE_LIGHT,
        (ThemeId::ClassicBlue, true) => &CLASSIC_BLUE_DARK,
    }
}

pub(super) fn resolve(id: ThemeId, dark: bool) -> ResolvedPalette {
    let spec = hex(id, dark);
    let palette = ThemePalette {
        primary: rgb(spec.primary),
        on_primary: rgb(spec.on_primary),
        primary_hover: rgb(spec.primary_hover),
        primary_container: rgb(spec.primary_container),
        on_primary_container: rgb(spec.on_primary_container),
        secondary: rgb(spec.secondary),
        secondary_container: rgb(spec.secondary_container),
        on_secondary_container: rgb(spec.on_secondary_container),
        background: rgb(spec.background),
        surface: rgb(spec.surface),
        surface_alt: rgb(spec.surface_alt),
        surface_hover: rgb(spec.surface_hover),
        text: rgb(spec.text),
        text_muted: rgb(spec.text_muted),
        border: rgb(spec.border),
        divider: rgb(spec.divider),
    };
    let (semantic, extensions) = if dark {
        (
            SemanticPalette {
                success: rgb("81D6A0"),
                on_success: rgb("101215"),
                success_container: rgb("193D2A"),
                warning: rgb("F2C46D"),
                on_warning: rgb("101215"),
                warning_container: rgb("4B3518"),
                danger: rgb("FFB4AB"),
                on_danger: rgb("101215"),
                danger_container: rgb("5B2525"),
            },
            ThemeExtensions {
                primary_text: palette.primary,
                window_border: rgb("3A414A"),
                overlay: rgba("0000008C"),
                shadow: rgba("00000066"),
                task_todo: rgb("1D2026"),
                task_progress: rgb("1B2535"),
                task_done: rgb("1B2B23"),
                task_overdue: rgb("3A211F"),
            },
        )
    } else {
        (
            SemanticPalette {
                success: rgb("176B3A"),
                on_success: rgb("FFFFFF"),
                success_container: rgb("E6F4EA"),
                warning: rgb("8A4B08"),
                on_warning: rgb("FFFFFF"),
                warning_container: rgb("FFF1D6"),
                danger: rgb("B3261E"),
                on_danger: rgb("FFFFFF"),
                danger_container: rgb("FCE8E7"),
            },
            ThemeExtensions {
                primary_text: palette.primary_hover,
                window_border: rgb("C9CFD6"),
                overlay: rgba("0F121659"),
                shadow: rgba("1418201F"),
                task_todo: rgb("F4F5F7"),
                task_progress: rgb("EEF4FF"),
                task_done: rgb("EDF7F1"),
                task_overdue: rgb("FFF1F0"),
            },
        )
    };
    ResolvedPalette {
        palette,
        semantic,
        extensions,
    }
}

pub(super) fn rgb(hex: &str) -> Color {
    let (r, g, b) = channels(hex);
    Color::from_rgb_u8(r, g, b)
}

/// THEME-01 用 `#RRGGBBAA`；Slint 构造函数按 ARGB 参数顺序。
fn rgba(hex: &str) -> Color {
    let (r, g, b) = channels(hex);
    let alpha = u8::from_str_radix(&hex[6..8], 16).unwrap_or(0xFF);
    Color::from_argb_u8(alpha, r, g, b)
}

fn channels(hex: &str) -> (u8, u8, u8) {
    let channel = |start: usize| u8::from_str_radix(&hex[start..start + 2], 16).unwrap_or(0);
    (channel(0), channel(2), channel(4))
}

const MINT_LIGHT: PaletteHex = PaletteHex {
    primary: "087D70",
    on_primary: "FFFFFF",
    primary_hover: "06695F",
    primary_container: "DDF3EC",
    on_primary_container: "07584F",
    secondary: "4C756B",
    secondary_container: "E3EFEA",
    on_secondary_container: "304D45",
    background: "F4FAF8",
    surface: "FFFFFF",
    surface_alt: "EAF5F1",
    surface_hover: "E0F0E9",
    text: "1F3933",
    text_muted: "546F66",
    border: "738B81",
    divider: "D6E7E0",
};

const MINT_DARK: PaletteHex = PaletteHex {
    primary: "6ED5C2",
    on_primary: "073A33",
    primary_hover: "8AE2D1",
    primary_container: "16483F",
    on_primary_container: "B7F1E3",
    secondary: "A8C8BC",
    secondary_container: "293F38",
    on_secondary_container: "D3E9DF",
    background: "101B19",
    surface: "172521",
    surface_alt: "20332D",
    surface_hover: "294039",
    text: "E6F2ED",
    text_muted: "B0C5BB",
    border: "6E8E83",
    divider: "344B42",
};

const NAVY_LIGHT: PaletteHex = PaletteHex {
    primary: "355C8C",
    on_primary: "FFFFFF",
    primary_hover: "294A73",
    primary_container: "E0EBF8",
    on_primary_container: "233F61",
    secondary: "566C84",
    secondary_container: "E6ECF3",
    on_secondary_container: "34475D",
    background: "F4F7FB",
    surface: "FFFFFF",
    surface_alt: "EAF0F7",
    surface_hover: "E1EAF4",
    text: "24364B",
    text_muted: "55697F",
    border: "71859D",
    divider: "D8E2EE",
};

const NAVY_DARK: PaletteHex = PaletteHex {
    primary: "A4C7F3",
    on_primary: "173451",
    primary_hover: "BCD7F8",
    primary_container: "263F5B",
    on_primary_container: "D6E7FF",
    secondary: "B4C4D8",
    secondary_container: "303F52",
    on_secondary_container: "DEE7F2",
    background: "111923",
    surface: "1A2634",
    surface_alt: "243346",
    surface_hover: "2D4055",
    text: "E8EEF7",
    text_muted: "B5C2D2",
    border: "768EA8",
    divider: "35475C",
};

const AMBER_LIGHT: PaletteHex = PaletteHex {
    primary: "9C5413",
    on_primary: "FFFFFF",
    primary_hover: "82420D",
    primary_container: "FBE8CD",
    on_primary_container: "6A390C",
    secondary: "80613A",
    secondary_container: "F3E8D7",
    on_secondary_container: "5D452A",
    background: "FFFAF3",
    surface: "FFFFFF",
    surface_alt: "FFF0DD",
    surface_hover: "FCE9D1",
    text: "4C3926",
    text_muted: "755D43",
    border: "98764F",
    divider: "EBDCC8",
};

const AMBER_DARK: PaletteHex = PaletteHex {
    primary: "F3B96F",
    on_primary: "48270A",
    primary_hover: "FFCC8D",
    primary_container: "573719",
    on_primary_container: "FFE0B7",
    secondary: "D8BC91",
    secondary_container: "483721",
    on_secondary_container: "F0DDBF",
    background: "1D1711",
    surface: "292016",
    surface_alt: "382B1D",
    surface_hover: "453522",
    text: "F6EBDD",
    text_muted: "D1BDA3",
    border: "9B7F58",
    divider: "4B3A27",
};

const CORAL_LIGHT: PaletteHex = PaletteHex {
    primary: "B92E3D",
    on_primary: "FFFFFF",
    primary_hover: "A12534",
    primary_container: "FBE4E6",
    on_primary_container: "7D1F2B",
    secondary: "96565D",
    secondary_container: "F7E7E9",
    on_secondary_container: "64363D",
    background: "FFF7F7",
    surface: "FFFFFF",
    surface_alt: "FCEBED",
    surface_hover: "F8E1E4",
    text: "4D2C30",
    text_muted: "7A555B",
    border: "A36D75",
    divider: "EED8DC",
};

const CORAL_DARK: PaletteHex = PaletteHex {
    primary: "FF9AA0",
    on_primary: "5A1720",
    primary_hover: "FFB3B6",
    primary_container: "5B252D",
    on_primary_container: "FFD9DC",
    secondary: "DDB2B7",
    secondary_container: "4B3035",
    on_secondary_container: "F2D9DC",
    background: "1F1417",
    surface: "2B1D21",
    surface_alt: "3A252B",
    surface_hover: "482D34",
    text: "F7E9EB",
    text_muted: "D4B8BD",
    border: "A9717B",
    divider: "533840",
};

const VIOLET_LIGHT: PaletteHex = PaletteHex {
    primary: "6946AD",
    on_primary: "FFFFFF",
    primary_hover: "583895",
    primary_container: "EEE6FC",
    on_primary_container: "482C83",
    secondary: "705F89",
    secondary_container: "EFEAF5",
    on_secondary_container: "514368",
    background: "F9F7FD",
    surface: "FFFFFF",
    surface_alt: "F0EBF9",
    surface_hover: "EAE3F6",
    text: "3A3150",
    text_muted: "6C607C",
    border: "8D7AA8",
    divider: "E4DDF0",
};

const VIOLET_DARK: PaletteHex = PaletteHex {
    primary: "C3A8FF",
    on_primary: "35205F",
    primary_hover: "D5C1FF",
    primary_container: "3C2B5E",
    on_primary_container: "E9DBFF",
    secondary: "C8B9E0",
    secondary_container: "40364F",
    on_secondary_container: "E7DDF6",
    background: "191521",
    surface: "241E30",
    surface_alt: "302840",
    surface_hover: "3A304B",
    text: "F0EAF9",
    text_muted: "C6B9D9",
    border: "89799D",
    divider: "4B405E",
};

const GRAPHITE_LIGHT: PaletteHex = PaletteHex {
    primary: "48566A",
    on_primary: "FFFFFF",
    primary_hover: "364253",
    primary_container: "E6EBF1",
    on_primary_container: "2C3746",
    secondary: "586575",
    secondary_container: "E9EDF1",
    on_secondary_container: "394553",
    background: "F6F7F9",
    surface: "FFFFFF",
    surface_alt: "EBEEF2",
    surface_hover: "E2E6EC",
    text: "2C3542",
    text_muted: "5A6675",
    border: "768291",
    divider: "DCE1E8",
};

const GRAPHITE_DARK: PaletteHex = PaletteHex {
    primary: "BCC8D8",
    on_primary: "273342",
    primary_hover: "D4DDE8",
    primary_container: "303C4B",
    on_primary_container: "E2E9F2",
    secondary: "BAC5D2",
    secondary_container: "37424F",
    on_secondary_container: "E0E6EE",
    background: "15191F",
    surface: "20262F",
    surface_alt: "2B333E",
    surface_hover: "35404D",
    text: "EDF0F5",
    text_muted: "B9C1CC",
    border: "7F8D9E",
    divider: "424D5B",
};

const CLASSIC_BLUE_LIGHT: PaletteHex = PaletteHex {
    primary: "2E6BE6",
    on_primary: "FFFFFF",
    primary_hover: "245ACB",
    primary_container: "E5EEFF",
    on_primary_container: "173E89",
    secondary: "526B91",
    secondary_container: "E9EFF8",
    on_secondary_container: "344C70",
    background: "F5F8FF",
    surface: "FFFFFF",
    surface_alt: "EAF1FF",
    surface_hover: "E0EAFE",
    text: "1F3152",
    text_muted: "546989",
    border: "6E84AC",
    divider: "D7E2F5",
};

const CLASSIC_BLUE_DARK: PaletteHex = PaletteHex {
    primary: "8FB3FF",
    on_primary: "102C5F",
    primary_hover: "A9C4FF",
    primary_container: "243F70",
    on_primary_container: "DCE8FF",
    secondary: "B5C8E8",
    secondary_container: "2E3F59",
    on_secondary_container: "DCE7F8",
    background: "111A2A",
    surface: "1A2740",
    surface_alt: "243654",
    surface_hover: "2D4265",
    text: "E8EFFC",
    text_muted: "B6C6E4",
    border: "7490BC",
    divider: "344968",
};
