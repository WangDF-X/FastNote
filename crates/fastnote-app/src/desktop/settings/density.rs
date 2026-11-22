use std::time::Duration;

use fastnote_ui::{MainWindow, ShellDensity};
use slint::{ComponentHandle, Timer};

use crate::desktop::runtime::Runtime;

/// 仅保留九个滚动数值和当前轻量路由，不复制列表、选区或正文。
struct ScrollSnapshot {
    route: String,
    values: [f32; 9],
}

impl ScrollSnapshot {
    fn capture(window: &MainWindow) -> Self {
        Self {
            route: window.get_route_debug().to_string(),
            values: [
                window.get_today_scroll_y(),
                window.get_settings_scroll_y(),
                window.get_note_scroll_y(),
                window.get_note_preview_scroll_y(),
                window.get_journal_scroll_y(),
                window.get_journal_preview_scroll_y(),
                window.get_board_scroll_y(),
                window.get_calendar_scroll_y(),
                window.get_calendar_day_scroll_y(),
            ],
        }
    }

    fn restore(self, window: &MainWindow) {
        if window.get_route_debug() != self.route {
            return;
        }
        let [today, settings, notes, note_preview, journal, journal_preview, board, calendar, calendar_day] =
            self.values;
        window.set_today_scroll_y(today);
        window.set_settings_scroll_y(settings);
        window.set_note_scroll_y(notes);
        window.set_note_preview_scroll_y(note_preview);
        window.set_journal_scroll_y(journal);
        window.set_journal_preview_scroll_y(journal_preview);
        window.set_board_scroll_y(board);
        window.set_calendar_scroll_y(calendar);
        window.set_calendar_day_scroll_y(calendar_day);
    }
}

impl Runtime {
    pub(super) fn apply_main_density(&self, compact: bool) {
        let target = self
            .with_ui(|ui| {
                let window = ui.shell.component();
                let density = window.global::<ShellDensity>();
                if density.get_compact() == compact {
                    return None;
                }
                let snapshot = ScrollSnapshot::capture(window);
                let token = window.get_density_scroll_token().wrapping_add(1);
                window.set_density_scroll_token(token);
                density.set_compact(compact);
                Some((window.as_weak(), snapshot, token))
            })
            .flatten();
        if let Some((target, snapshot, token)) = target {
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(window) = target.upgrade() {
                    if window.get_density_scroll_token() == token {
                        snapshot.restore(&window);
                    }
                }
            });
        }
    }
}
