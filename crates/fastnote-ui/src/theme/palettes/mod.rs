//! THEME-01 §4–§5：九套主题 × 双模式的正式生产色板。
//!
//! 色值只在此处维护；Slint 组件通过 `ShellPalette` 消费解析后的令牌，
//! 业务组件不得再写主题 HEX。保留的六套在 `legacy`，2026-12-09 增补的三套在
//! `pack_a`；`primary_text` 是文字与图标专用的可读主色，不与填充色混用。

use fastnote_core::ThemeId;
use slint::Color;

mod legacy;
mod pack_a;

use legacy::*;
use pack_a::*;

/// 一套主题在单一明暗模式下的 17 个基础角色（HEX，不含 `#`）。
pub(super) struct PaletteHex {
    pub primary: &'static str,
    pub on_primary: &'static str,
    pub primary_hover: &'static str,
    /// 文字/图标专用主色：在背景与任务底色上至少 4.5:1。
    pub primary_text: &'static str,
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

/// 固定扩展令牌；`primary_text` 随主题的明暗模式变化。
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
        (ThemeId::GrayGreen, false) => &GRAY_GREEN_LIGHT,
        (ThemeId::GrayGreen, true) => &GRAY_GREEN_DARK,
        (ThemeId::InkNeon, false) => &INK_NEON_LIGHT,
        (ThemeId::InkNeon, true) => &INK_NEON_DARK,
        (ThemeId::WarmYellow, false) => &WARM_YELLOW_LIGHT,
        (ThemeId::WarmYellow, true) => &WARM_YELLOW_DARK,
        (ThemeId::Mint, false) => &MINT_LIGHT,
        (ThemeId::Mint, true) => &MINT_DARK,
        (ThemeId::Navy, false) => &NAVY_LIGHT,
        (ThemeId::Navy, true) => &NAVY_DARK,
        (ThemeId::Amber, false) => &AMBER_LIGHT,
        (ThemeId::Amber, true) => &AMBER_DARK,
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
    let primary_text = rgb(spec.primary_text);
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
                primary_text,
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
                primary_text,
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
