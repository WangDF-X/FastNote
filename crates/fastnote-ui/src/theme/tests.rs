use fastnote_core::ThemeId;
use slint::Color;

use super::palettes::{resolve, ResolvedPalette};

fn luminance(color: Color) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.red()) + 0.7152 * linear(color.green()) + 0.0722 * linear(color.blue())
}

fn contrast(foreground: Color, background: Color) -> f64 {
    let a = luminance(foreground);
    let b = luminance(background);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn assert_contrast(label: &str, foreground: Color, background: Color, minimum: f64) {
    let ratio = contrast(foreground, background);
    assert!(ratio >= minimum, "{label}: {ratio:.3} < {minimum}");
}

fn for_each_palette(mut check: impl FnMut(ThemeId, bool, &ResolvedPalette)) {
    for id in ThemeId::ALL {
        for dark in [false, true] {
            check(id, dark, &resolve(id, dark));
        }
    }
}

#[test]
fn test_text_roles_meet_contrast_on_all_actual_surfaces_for_nine_palettes() {
    for_each_palette(|id, dark, resolved| {
        let p = &resolved.palette;
        let e = &resolved.extensions;
        for (name, background) in [
            ("background", p.background),
            ("surface", p.surface),
            ("surface-alt", p.surface_alt),
            ("surface-hover", p.surface_hover),
            ("task-todo", e.task_todo),
            ("task-progress", e.task_progress),
            ("task-done", e.task_done),
            ("task-overdue", e.task_overdue),
        ] {
            let label = format!("{} dark={dark} text/{name}", id.as_str());
            assert_contrast(&label, p.text, background, 7.0);
            let label = format!("{} dark={dark} text-muted/{name}", id.as_str());
            assert_contrast(&label, p.text_muted, background, 4.5);
            let label = format!("{} dark={dark} primary-text/{name}", id.as_str());
            assert_contrast(&label, e.primary_text, background, 4.5);
        }
    });
}

#[test]
fn test_filled_primary_and_semantic_buttons_keep_their_own_foregrounds_in_all_states() {
    for_each_palette(|id, dark, resolved| {
        let p = &resolved.palette;
        let s = &resolved.semantic;
        let label =
            |kind: &str, state: &str| format!("{} dark={dark} on-{kind}/{state}", id.as_str());
        assert_contrast(&label("primary", "default"), p.on_primary, p.primary, 4.5);
        assert_contrast(
            &label("primary", "hover"),
            p.on_primary,
            p.primary_hover,
            4.5,
        );
        for (kind, background, foreground) in [
            ("success", s.success, s.on_success),
            ("warning", s.warning, s.on_warning),
            ("danger", s.danger, s.on_danger),
        ] {
            let states = if dark {
                [
                    background,
                    background.brighter(0.04),
                    background.brighter(0.08),
                ]
            } else {
                [background, background.darker(0.10), background.darker(0.25)]
            };
            for (index, state) in states.into_iter().enumerate() {
                assert_contrast(
                    &label(kind, ["default", "hover", "pressed"][index]),
                    foreground,
                    state,
                    4.5,
                );
            }
        }
    });
}

#[test]
fn test_container_pairs_and_semantic_soft_containers_are_readable() {
    for_each_palette(|id, dark, resolved| {
        let p = &resolved.palette;
        let s = &resolved.semantic;
        let label = format!("{} dark={dark}", id.as_str());
        assert_contrast(
            &format!("{label} on-primary-container"),
            p.on_primary_container,
            p.primary_container,
            4.5,
        );
        assert_contrast(
            &format!("{label} on-secondary-container"),
            p.on_secondary_container,
            p.secondary_container,
            4.5,
        );
        for (kind, foreground, background) in [
            ("success", s.success, s.success_container),
            ("warning", s.warning, s.warning_container),
            ("danger", s.danger, s.danger_container),
        ] {
            assert_contrast(
                &format!("{label} {kind}/container"),
                foreground,
                background,
                4.5,
            );
        }
    });
}

#[test]
fn test_control_borders_and_task_state_marks_reach_three_to_one() {
    for_each_palette(|id, dark, resolved| {
        let p = &resolved.palette;
        let s = &resolved.semantic;
        let e = &resolved.extensions;
        for (name, background) in [
            ("surface", p.surface),
            ("background", p.background),
            ("surface-alt", p.surface_alt),
        ] {
            let label = format!("{} dark={dark} border/{name}", id.as_str());
            assert_contrast(&label, p.border, background, 3.0);
        }
        // 任务行的进度标记改用 primary-text，保证亮黄/亮青主题也看得见。
        assert_contrast(
            &format!("{} dark={dark} primary-text/task-progress", id.as_str()),
            e.primary_text,
            e.task_progress,
            3.0,
        );
        assert_contrast(
            &format!("{} dark={dark} success/task-done", id.as_str()),
            s.success,
            e.task_done,
            3.0,
        );
        assert_contrast(
            &format!("{} dark={dark} danger/task-overdue", id.as_str()),
            s.danger,
            e.task_overdue,
            3.0,
        );
    });
}

/// D-UI-01 / AC-UI-13：任务行辅助文字必须在其实际底色上达到 4.5:1，
/// 不只是图标标记的 3:1。派生规则与 `ui/tasks/task-style.slint` 保持一致。
#[test]
fn test_task_auxiliary_text_meets_four_point_five_on_actual_row_backgrounds() {
    for_each_palette(|id, dark, resolved| {
        let s = &resolved.semantic;
        let e = &resolved.extensions;
        let danger = if dark {
            s.danger.brighter(0.04)
        } else {
            s.danger.darker(0.08)
        };
        let warning = if dark {
            s.warning.brighter(0.04)
        } else {
            s.warning.darker(0.12)
        };
        let success = if dark {
            s.success.brighter(0.04)
        } else {
            s.success.darker(0.12)
        };
        let accent = e.primary_text;
        for (name, background) in [
            ("task-todo", e.task_todo),
            ("task-progress", e.task_progress),
            ("task-done", e.task_done),
            ("task-overdue", e.task_overdue),
        ] {
            for (kind, foreground) in [
                ("danger", danger),
                ("warning", warning),
                ("success", success),
                ("accent", accent),
            ] {
                let label = format!("{} dark={dark} {kind}/{name}", id.as_str());
                assert_contrast(&label, foreground, background, 4.5);
            }
        }
    });
}

#[test]
fn test_classic_blue_light_brand_color_and_all_nine_primary_colors_are_distinct() {
    let classic = resolve(ThemeId::ClassicBlue, false);
    assert_eq!(
        classic.palette.primary,
        Color::from_rgb_u8(0x2E, 0x6B, 0xE6)
    );
    let mut colors = Vec::new();
    for id in ThemeId::ALL {
        let primary = resolve(id, false).palette.primary;
        assert!(
            !colors.contains(&primary),
            "duplicate light primary for {id:?}"
        );
        colors.push(primary);
    }
    assert_eq!(colors.len(), 9);
}

/// 三套新增主题以参考图的中性底色、正文和语义角色为锚点，防止后续微调漂移。
#[test]
fn test_reference_palettes_keep_their_documenting_backgrounds_and_text() {
    for (id, background, surface, text) in [
        (ThemeId::GrayGreen, 0xED, 0xFF, 0x1A),
        (ThemeId::WarmYellow, 0xF7, 0xFF, 0x11),
    ] {
        let palette = resolve(id, false).palette;
        assert_eq!(palette.background.red(), background, "{id:?} background");
        assert_eq!(palette.surface.red(), surface, "{id:?} surface");
        assert_eq!(palette.text.red(), text, "{id:?} text");
    }
    // 墨黑霓虹的浅色版是推导出的浅底，深色版才使用参考图的 #161823。
    let dark = resolve(ThemeId::InkNeon, true).palette;
    assert_eq!(dark.background, Color::from_rgb_u8(0x16, 0x18, 0x23));
    assert_eq!(dark.surface, Color::from_rgb_u8(0x25, 0x26, 0x32));
    // 亮黄保留参考原色，靠 primary-text 承载文字可读性。
    assert_eq!(
        resolve(ThemeId::WarmYellow, false).palette.primary,
        Color::from_rgb_u8(0xFF, 0xD1, 0x00)
    );
}

#[test]
fn test_overlay_and_shadow_keep_rgba_channel_order_and_existing_alpha() {
    let light = resolve(ThemeId::ClassicBlue, false).extensions;
    assert_eq!(light.overlay.alpha(), 0x59);
    assert_eq!(light.shadow.alpha(), 0x1F);
    let dark = resolve(ThemeId::ClassicBlue, true).extensions;
    assert_eq!(dark.overlay.alpha(), 0x8C);
    assert_eq!(dark.shadow.alpha(), 0x66);
    assert_eq!(dark.overlay.red(), 0);
    assert_eq!(dark.overlay.green(), 0);
    assert_eq!(dark.overlay.blue(), 0);
}

#[test]
fn test_theme_options_follow_declared_order_and_mark_the_selected_identity() {
    let options = super::theme_options(ThemeId::Violet, true);
    assert_eq!(options.len(), ThemeId::ALL.len());
    for (option, expected) in options.iter().zip(ThemeId::ALL) {
        assert_eq!(option.id.as_str(), expected.as_str());
        assert_eq!(option.name.as_str(), expected.label());
        assert_eq!(option.selected, expected == ThemeId::Violet);
        let palette = resolve(expected, true);
        assert_eq!(option.primary, palette.palette.primary);
        assert_eq!(option.container, palette.palette.primary_container);
        assert_eq!(option.background, palette.palette.background);
        assert_eq!(option.surface, palette.palette.surface);
    }
}

#[test]
fn test_theme_bridge_updates_every_top_level_component_and_standard_widgets() {
    // 静态接线回归检查；仅验证全局同步接口存在，不宣称界面或交互已验收。
    let source = include_str!("../theme.rs");
    for component in ["main", "ball", "menu"] {
        if component == "main" {
            assert!(source.contains("project(main.global::<ShellPalette>()"));
            assert!(source.contains("main.global::<Palette>().set_color_scheme(scheme(dark))"));
        } else {
            assert!(source.contains("project(ball.global::<ShellPalette>()"));
            assert!(source.contains("project(menu.global::<ShellPalette>()"));
            assert!(source.contains("ball.global::<Palette>().set_color_scheme(scheme(dark))"));
            assert!(source.contains("menu.global::<Palette>().set_color_scheme(scheme(dark))"));
        }
    }
}

#[test]
fn test_brand_images_use_existing_reversed_asset_only_for_effective_dark_theme() {
    let palette = include_str!("../../ui/palette.slint");
    for (name, light_asset) in [
        ("brand-icon", "fastnote-app-icon.svg"),
        ("brand-icon-small", "fastnote-app-icon-small.svg"),
    ] {
        let prefix = format!("out property <image> {name}:");
        let expression = palette
            .lines()
            .find_map(|line| line.trim().strip_prefix(&prefix))
            .unwrap();
        let expected = format!(
            "dark ? @image-url(\"../../../ui/branding/fastnote-app-icon-reversed.svg\") : @image-url(\"../../../ui/branding/{light_asset}\");"
        );
        assert_eq!(expression.trim(), expected);
    }
    let main = include_str!("../../ui/app-window.slint");
    assert!(main.contains("icon: ShellPalette.brand-icon;"));
    let sidebar = include_str!("../../ui/components/sidebar-date.slint");
    assert!(main.contains("SidebarDate {"));
    assert!(sidebar.contains("source: ShellPalette.brand-icon;"));
    for source in [
        include_str!("../../ui/components/title-bar.slint"),
        include_str!("../../ui/floating-ball.slint"),
    ] {
        assert!(source.contains("source: ShellPalette.brand-icon-small;"));
    }
}

#[test]
fn test_theme_control_is_only_at_the_right_of_the_settings_row() {
    let source = include_str!("../../ui/app-window.slint");
    let settings = source.find("focus-key: \"nav:设置\"").unwrap();
    let end = source[settings..].find("ThemeSwitch {").unwrap() + settings;
    assert!(!source.contains("sidebar-theme"));
    assert_eq!(source.matches("ThemeSwitch {").count(), 1);
    // 同一行：设置项收窄，按钮贴右且垂直居中（行高 64、按钮 36）。
    let row_start = source[..end].rfind("height: 64px;").unwrap();
    assert!(source[row_start..end].contains("width: parent.width - 64px;"));
    let block = &source[end..];
    assert!(block.contains("x: parent.width - 48px;"));
    assert!(block.contains("y: 14px;"));
    assert!(block.contains("mode: root.theme-mode;"));
    assert!(block.contains("root.route_action(\"desktop:theme:cycle\")"));
    assert!(block.contains("root.desktop-state == 1 && !root.desktop-busy && !root.dialog-visible"));
    assert!(!include_str!("../../ui/components/general-settings.slint").contains("ThemeSwitch"));
}

#[test]
fn test_theme_switch_is_one_icon_button_with_three_state_images_and_no_visible_text() {
    let source = include_str!("../../ui/components/theme-switch.slint");
    assert!(source.contains("width: 36px;"));
    assert!(source.contains("height: 36px;"));
    assert!(source.contains("accessible-role: button;"));
    assert!(source.contains("accessible-label:"));
    assert!(!source.contains("Text {"));
    assert!(!source.contains("radio-button"));
    assert_eq!(source.matches("Image {").count(), 1);
    for mode in ["system", "light", "dark"] {
        assert!(source.contains(&format!("theme-{mode}.svg")));
    }
    assert!(source.contains("source: root.mode == \"light\""));
    assert!(source.contains("root.mode == \"dark\" ? @image-url"));
    assert!(source.contains("ShellFocus.claim(\"theme-switch\")"));
    assert!(source.contains("root.cycle();"));
    assert!(source.contains("event.text == \"\\n\" || event.text == \" \""));
}

#[test]
fn test_window_edge_is_neutral_and_more_distinct_than_regular_dividers_in_both_themes() {
    for dark in [false, true] {
        let edge = resolve(ThemeId::ClassicBlue, dark).extensions.window_border;
        let channels = [edge.red(), edge.green(), edge.blue()];
        assert!(channels.iter().max().unwrap() - channels.iter().min().unwrap() <= 24);
        let p = resolve(ThemeId::ClassicBlue, dark).palette;
        assert_ne!(edge, p.primary);
        for background in [p.background, p.surface] {
            let ratio = contrast(edge, background);
            assert!(ratio >= 1.25, "dark={dark}, edge contrast={ratio:.2}");
        }
    }
}
