//! THEME-01 §9：把解析后的颜色令牌投影到三个独立顶层组件的自绘调色板。
//!
//! 颜色数据集中在 `theme/palettes.rs`；Slint 组件只消费 `ShellPalette`
//! 语义令牌，不保存第二套主题值。

use fastnote_core::ThemeId;
use slint::language::ColorScheme;
use slint::ComponentHandle;

use crate::{BallMenuWindow, FloatingBall, MainWindow, Palette, ShellPalette, ThemeOption};

mod palettes;

/// ARCH-05 §7 / THEME-01 §7.3–7.4：同步主窗、悬浮球和入口菜单。
/// 必须从 UI 线程调用；隐藏组件也更新，确保重新显示的第一帧使用正确主题。
pub fn apply_theme(
    main: &MainWindow,
    ball: &FloatingBall,
    menu: &BallMenuWindow,
    theme: ThemeId,
    dark: bool,
) {
    let resolved = palettes::resolve(theme, dark);
    project(main.global::<ShellPalette>(), &resolved, dark);
    main.global::<Palette>().set_color_scheme(scheme(dark));
    apply_entry_theme(ball, menu, theme, dark);
}

/// THEME-01 §7.4：无主窗时只更新已存在的入口组件，不为了换主题创建主窗。
pub fn apply_entry_theme(ball: &FloatingBall, menu: &BallMenuWindow, theme: ThemeId, dark: bool) {
    let resolved = palettes::resolve(theme, dark);
    project(ball.global::<ShellPalette>(), &resolved, dark);
    project(menu.global::<ShellPalette>(), &resolved, dark);
    ball.global::<Palette>().set_color_scheme(scheme(dark));
    menu.global::<Palette>().set_color_scheme(scheme(dark));
}

fn scheme(dark: bool) -> ColorScheme {
    if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

/// THEME-01 §11.1：设置页主题色卡数据，由正式色板生成，不在 Slint 内复制 HEX。
pub fn theme_options(selected: ThemeId, dark: bool) -> Vec<ThemeOption> {
    ThemeId::ALL
        .into_iter()
        .map(|theme| {
            let palette = palettes::hex(theme, dark);
            ThemeOption {
                id: theme.as_str().into(),
                name: theme.label().into(),
                primary: palettes::rgb(palette.primary),
                container: palettes::rgb(palette.primary_container),
                background: palettes::rgb(palette.background),
                surface: palettes::rgb(palette.surface),
                selected: theme == selected,
            }
        })
        .collect()
}

fn project(global: ShellPalette, resolved: &palettes::ResolvedPalette, dark: bool) {
    let palette = &resolved.palette;
    let semantic = &resolved.semantic;
    let extensions = &resolved.extensions;
    global.set_dark(dark);
    global.set_primary(palette.primary);
    global.set_on_primary(palette.on_primary);
    global.set_primary_hover(palette.primary_hover);
    global.set_primary_container(palette.primary_container);
    global.set_on_primary_container(palette.on_primary_container);
    global.set_secondary(palette.secondary);
    global.set_secondary_container(palette.secondary_container);
    global.set_on_secondary_container(palette.on_secondary_container);
    global.set_background(palette.background);
    global.set_surface(palette.surface);
    global.set_surface_alt(palette.surface_alt);
    global.set_surface_hover(palette.surface_hover);
    global.set_text(palette.text);
    global.set_text_muted(palette.text_muted);
    global.set_border(palette.border);
    global.set_divider(palette.divider);
    global.set_success(semantic.success);
    global.set_on_success(semantic.on_success);
    global.set_success_container(semantic.success_container);
    global.set_warning(semantic.warning);
    global.set_on_warning(semantic.on_warning);
    global.set_warning_container(semantic.warning_container);
    global.set_danger(semantic.danger);
    global.set_on_danger(semantic.on_danger);
    global.set_danger_container(semantic.danger_container);
    global.set_primary_text(extensions.primary_text);
    global.set_window_border(extensions.window_border);
    global.set_overlay(extensions.overlay);
    global.set_shadow(extensions.shadow);
    global.set_task_todo(extensions.task_todo);
    global.set_task_progress(extensions.task_progress);
    global.set_task_done(extensions.task_done);
    global.set_task_overdue(extensions.task_overdue);
}

#[cfg(test)]
mod tests;
