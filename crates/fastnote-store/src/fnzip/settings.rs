use std::collections::HashSet;

use fastnote_core::{DesktopSetting, DesktopSettings, ShortcutCommand};
use rusqlite::{params, Connection};

use crate::data::DataError;

use super::{format::Setting, invalid};

pub(super) const DEVICE_KEYS: [&str; 7] = [
    "general.autostart",
    "general.first_run_done",
    "appearance.ball_position",
    "data.backup_dir",
    "data.manual_backup_notice_ack",
    "data.full_export_notice_ack",
    "window.main_geometry",
];
pub(super) const PORTABLE_KEYS: [&str; 13] = [
    "general.entry_mode",
    "general.close_behavior",
    "hotkeys.enabled",
    "appearance.theme",
    "appearance.theme_id",
    "appearance.density",
    "appearance.ball_size",
    "appearance.ball_opacity",
    "appearance.week_starts_on",
    "tasks.default_sort",
    "today.show_unscheduled",
    "today.show_completed",
    "today.later_collapsed",
];

pub(super) fn portable(key: &str) -> bool {
    ShortcutCommand::from_key(key).is_some() || PORTABLE_KEYS.contains(&key)
}

fn change(setting: &Setting) -> Result<DesktopSetting, DataError> {
    use fastnote_core::derive::calendar::WeekStart;
    use fastnote_core::{CloseBehavior, DisplayDensity, EntryMode, ThemeId, ThemeMode, TodaySort};
    let value = &setting.value;
    let boolean = || crate::settings::parse_bool(value).ok_or_else(invalid);
    let number = || {
        value
            .parse::<u32>()
            .ok()
            .filter(|number| number.to_string() == *value)
            .ok_or_else(invalid)
    };
    Ok(match setting.key.as_str() {
        "general.entry_mode" => {
            DesktopSetting::EntryMode(EntryMode::parse(value).ok_or_else(invalid)?)
        }
        "general.close_behavior" => {
            DesktopSetting::CloseBehavior(CloseBehavior::parse(value).ok_or_else(invalid)?)
        }
        "hotkeys.enabled" => DesktopSetting::HotkeysEnabled(boolean()?),
        "appearance.theme" => DesktopSetting::Theme(ThemeMode::parse(value).ok_or_else(invalid)?),
        "appearance.theme_id" => {
            DesktopSetting::ThemeId(ThemeId::parse(value).ok_or_else(invalid)?)
        }
        "appearance.density" => {
            DesktopSetting::Density(DisplayDensity::parse(value).ok_or_else(invalid)?)
        }
        "appearance.week_starts_on" => {
            DesktopSetting::WeekStart(WeekStart::parse(value).ok_or_else(invalid)?)
        }
        "appearance.ball_size" => {
            let number = number()?;
            if !fastnote_core::is_valid_ball_size(number) {
                return Err(invalid());
            }
            DesktopSetting::BallSize(number)
        }
        "appearance.ball_opacity" => {
            let number = number()?;
            if !fastnote_core::is_valid_ball_opacity(number) {
                return Err(invalid());
            }
            DesktopSetting::BallOpacity(number)
        }
        "tasks.default_sort" => {
            DesktopSetting::TodaySort(TodaySort::parse(value).ok_or_else(invalid)?)
        }
        "today.show_unscheduled" => DesktopSetting::TodayShowUnscheduled(boolean()?),
        "today.show_completed" => DesktopSetting::TodayShowCompleted(boolean()?),
        "today.later_collapsed" => DesktopSetting::TodayLaterCollapsed(boolean()?),
        key => DesktopSetting::Shortcut(
            ShortcutCommand::from_key(key).ok_or_else(invalid)?,
            value.clone(),
        ),
    })
}

pub(super) fn validate(settings: &[Setting]) -> Result<(), DataError> {
    let mut keys = HashSet::new();
    let mut candidate = DesktopSettings::default();
    for setting in settings {
        if setting.key.is_empty()
            || setting.key.len() > 128
            || setting.key.chars().any(|c| c.is_control())
            || !keys.insert(&setting.key)
            || setting.value.len() > 32768
        {
            return Err(invalid());
        }
        super::validate::timestamp(&setting.updated_at)?;
        if portable(&setting.key) {
            candidate.apply(&change(setting)?);
        }
    }
    for command in ShortcutCommand::ALL {
        fastnote_core::validate_shortcut(&candidate, command, candidate.binding(command))
            .map_err(|_| invalid())?;
    }
    Ok(())
}

pub(super) fn install(connection: &Connection, settings: &[Setting]) -> Result<(), DataError> {
    for setting in settings.iter().filter(|setting| portable(&setting.key)) {
        connection.execute("INSERT INTO app_settings(key,value,updated_at) VALUES(?1,?2,?3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at", params![setting.key, setting.value, setting.updated_at])?;
    }
    Ok(())
}

pub(super) fn keep_device(source: &Connection, target: &Connection) -> Result<(), DataError> {
    for key in DEVICE_KEYS {
        let mut statement =
            source.prepare("SELECT value,updated_at FROM app_settings WHERE key=?1")?;
        let mut rows = statement.query([key])?;
        if let Some(row) = rows.next()? {
            target.execute("INSERT INTO app_settings(key,value,updated_at) VALUES(?1,?2,?3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at", params![key, row.get::<_, String>(0)?, row.get::<_, String>(1)?])?;
        }
    }
    Ok(())
}
