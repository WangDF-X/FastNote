use fastnote_core::{DisplayDensity, ShortcutCommand};
use slint::language::ColorScheme;
use slint::winit_030::{winit::window::Theme, WinitWindowAccessor};
use slint::ComponentHandle;

use crate::desktop::runtime::Runtime;

impl Runtime {
    pub(in crate::desktop) fn capture_composing(&self) -> bool {
        self.capture
            .borrow()
            .as_ref()
            .is_some_and(|capture| capture.window.get_ime_composing())
    }

    pub(in crate::desktop) fn capture_reachable(&self) -> bool {
        self.capture.borrow().as_ref().is_some_and(|capture| {
            capture.window.window().is_visible()
                && capture
                    .window
                    .window()
                    .with_winit_window(|window| window.is_visible() != Some(false))
                    .unwrap_or(false)
        })
    }

    /// 只同步既有实例，主题/密度变化绝不能预建主窗或读取历史小记。
    pub(in crate::desktop) fn sync_capture_settings(&self) {
        let dark = self.effective_theme_is_dark();
        let compact = self.preview_density() == DisplayDensity::Compact;
        if let Some(capture) = self.capture.borrow().as_ref() {
            capture
                .window
                .global::<fastnote_ui::ShellPalette>()
                .set_dark(dark);
            capture
                .window
                .global::<fastnote_ui::ShellDensity>()
                .set_compact(compact);
            capture
                .window
                .global::<fastnote_ui::Palette>()
                .set_color_scheme(if dark {
                    ColorScheme::Dark
                } else {
                    ColorScheme::Light
                });
            capture.window.set_save_hint(
                fastnote_core::shortcut_label(
                    self.settings.borrow().binding(ShortcutCommand::SaveCurrent),
                )
                .into(),
            );
            capture.window.window().with_winit_window(|window| {
                window.set_theme(Some(if dark { Theme::Dark } else { Theme::Light }))
            });
        }
    }
}
