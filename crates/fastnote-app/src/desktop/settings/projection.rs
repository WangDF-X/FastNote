use fastnote_core::{
    DesktopSetting, DesktopSettings, DisplayDensity, ShortcutCommand, ThemeId, TodaySort,
};
use fastnote_ui::{SettingField, SettingsView, ShortcutRow};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{hotkeys::RegistrationStatus, SettingsSession};
use crate::desktop::runtime::Runtime;

#[cfg(test)]
mod tests;

fn field(
    session: &SettingsSession,
    settings: &DesktopSettings,
    sample: DesktopSetting,
) -> SettingField {
    let value = settings.value(&sample);
    let mut field = SettingField {
        busy: session.flow.busy(sample.key()),
        error: session.flow.error(sample.key()).into(),
        ..Default::default()
    };
    match value {
        DesktopSetting::EntryMode(v) => field.text = v.as_str().into(),
        DesktopSetting::Theme(v) => field.text = v.as_str().into(),
        DesktopSetting::ThemeId(v) => field.text = v.as_str().into(),
        DesktopSetting::Density(v) => field.text = v.as_str().into(),
        DesktopSetting::CloseBehavior(v) => field.text = v.as_str().into(),
        DesktopSetting::WeekStart(v) => field.text = v.as_str().into(),
        DesktopSetting::BallSize(v) | DesktopSetting::BallOpacity(v) => field.number = v as i32,
        DesktopSetting::TodaySort(v) => {
            field.number = match v {
                TodaySort::Priority => 0,
                TodaySort::DueDate => 1,
                TodaySort::CreatedDescending => 2,
            }
        }
        DesktopSetting::TodayShowUnscheduled(v)
        | DesktopSetting::TodayShowCompleted(v)
        | DesktopSetting::TodayLaterCollapsed(v)
        | DesktopSetting::Autostart(v)
        | DesktopSetting::HotkeysEnabled(v) => field.checked = v,
        _ => {}
    }
    field
}

fn reset_field(
    session: &SettingsSession,
    changes: Vec<DesktopSetting>,
    key: &'static str,
) -> SettingField {
    SettingField {
        busy: changes.iter().any(|change| session.flow.busy(change.key())),
        error: session.flow.error(key).into(),
        ..Default::default()
    }
}

impl Runtime {
    pub(in crate::desktop) fn preview_density(&self) -> DisplayDensity {
        self.settings_session
            .borrow()
            .preview(&self.settings.borrow())
            .density
    }
    pub(in crate::desktop) fn sync_setting_preview(&self) {
        let (preview, theme_pending, opacity) = {
            let session = self.settings_session.borrow();
            let confirmed = self.settings.borrow();
            (
                session.preview(&confirmed),
                session.requests.values().any(|request| {
                    !request.reset
                        && request.changes.iter().any(|c| {
                            matches!(c, DesktopSetting::Theme(_) | DesktopSetting::ThemeId(_))
                        })
                }),
                confirmed.ball_opacity,
            )
        };
        if theme_pending {
            self.preview_theme(preview.theme, preview.theme_id);
        } else {
            self.settle_theme(&[
                DesktopSetting::Theme(preview.theme),
                DesktopSetting::ThemeId(preview.theme_id),
            ]);
            self.sync_theme();
        }
        let compact = preview.density == DisplayDensity::Compact;
        self.apply_main_density(compact);
        self.ball
            .global::<fastnote_ui::ShellDensity>()
            .set_compact(compact);
        self.menu
            .global::<fastnote_ui::ShellDensity>()
            .set_compact(compact);
        self.ball.set_idle_opacity(opacity as f32 / 100.0);
        self.sync_capture_settings();
    }

    pub(in crate::desktop) fn sync_setting_view(&self) {
        let (view, rows, hints) = {
            let session = self.settings_session.borrow();
            let confirmed = self.settings.borrow();
            let settings = session.flow.project(&confirmed);
            let mut view = SettingsView {
                entry: field(
                    &session,
                    &settings,
                    DesktopSetting::EntryMode(Default::default()),
                ),
                autostart: field(&session, &settings, DesktopSetting::Autostart(false)),
                autostart_available: self.autostart_available.get(),
                close: field(
                    &session,
                    &settings,
                    DesktopSetting::CloseBehavior(Default::default()),
                ),
                theme: field(
                    &session,
                    &settings,
                    DesktopSetting::Theme(Default::default()),
                ),
                theme_id: field(
                    &session,
                    &settings,
                    DesktopSetting::ThemeId(ThemeId::ClassicBlue),
                ),
                theme_options: ModelRc::new(VecModel::from(fastnote_ui::theme_options(
                    settings.theme_id,
                    self.theme.borrow().dark(settings.theme),
                ))),
                density: field(
                    &session,
                    &settings,
                    DesktopSetting::Density(Default::default()),
                ),
                size: field(&session, &settings, DesktopSetting::BallSize(48)),
                opacity: field(&session, &settings, DesktopSetting::BallOpacity(90)),
                week: field(
                    &session,
                    &settings,
                    DesktopSetting::WeekStart(Default::default()),
                ),
                sort: field(
                    &session,
                    &settings,
                    DesktopSetting::TodaySort(Default::default()),
                ),
                unscheduled: field(
                    &session,
                    &settings,
                    DesktopSetting::TodayShowUnscheduled(true),
                ),
                completed: field(
                    &session,
                    &settings,
                    DesktopSetting::TodayShowCompleted(true),
                ),
                later: field(
                    &session,
                    &settings,
                    DesktopSetting::TodayLaterCollapsed(true),
                ),
                hotkeys: field(&session, &settings, DesktopSetting::HotkeysEnabled(true)),
                appearance_defaults: reset_field(
                    &session,
                    DesktopSettings::appearance_defaults(),
                    "appearance.defaults",
                ),
                task_defaults: reset_field(
                    &session,
                    DesktopSettings::task_defaults(),
                    "tasks.defaults",
                ),
                global_defaults: reset_field(
                    &session,
                    DesktopSettings::shortcut_defaults(true),
                    "hotkeys.defaults",
                ),
                local_defaults: reset_field(
                    &session,
                    DesktopSettings::shortcut_defaults(false),
                    "shortcuts.defaults",
                ),
                bindings_busy: session.bindings_busy(),
            };
            view.hotkeys.busy |= view.bindings_busy;
            view.global_defaults.busy |= view.bindings_busy;
            view.local_defaults.busy |= view.bindings_busy;
            let registry = self.hotkeys.borrow();
            let rows: Vec<_> = ShortcutCommand::ALL
                .into_iter()
                .map(|command| {
                    let status = if command.is_global() {
                        registry.status(command)
                    } else {
                        RegistrationStatus::Disabled
                    };
                    let error = if !session.flow.error(command.key()).is_empty() {
                        session.flow.error(command.key()).to_owned()
                    } else if command.is_global() {
                        status.error()
                    } else {
                        fastnote_core::validate_shortcut(
                            &confirmed,
                            command,
                            confirmed.binding(command),
                        )
                        .err()
                        .map(super::keyboard::shortcut_error)
                        .unwrap_or_default()
                    };
                    ShortcutRow {
                        key: command.key().into(),
                        label: command.label().into(),
                        binding: fastnote_core::shortcut_label(confirmed.binding(command)).into(),
                        status: if command.is_global() {
                            status.label().into()
                        } else {
                            "".into()
                        },
                        error: error.into(),
                        busy: session.bindings_busy(),
                    }
                })
                .collect();
            let hints: Vec<_> = ShortcutCommand::ALL
                .into_iter()
                .map(|command| fastnote_core::shortcut_label(confirmed.binding(command)).into())
                .collect();
            (view, rows, hints)
        };
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            let global_count = ShortcutCommand::GLOBAL.len();
            let navigation_end = global_count + ShortcutCommand::NAVIGATION.len();
            window.set_settings_view(view);
            window
                .set_global_shortcuts(ModelRc::new(VecModel::from(rows[..global_count].to_vec())));
            window.set_navigation_shortcuts(ModelRc::new(VecModel::from(
                rows[global_count..navigation_end].to_vec(),
            )));
            window.set_operation_shortcuts(ModelRc::new(VecModel::from(
                rows[navigation_end..].to_vec(),
            )));
            window.set_shortcut_hints(ModelRc::new(VecModel::from(hints)));
            window.set_hotkeys_all_failed(self.hotkeys.borrow().all_failed());
        });
        self.sync_shortcut_hints();
    }
}
