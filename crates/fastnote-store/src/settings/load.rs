use std::collections::HashMap;

use fastnote_core::{
    derive::calendar::WeekStart, BallPosition, CloseBehavior, DesktopSetting, DesktopSettings,
    DisplayDensity, EntryMode, ShortcutCommand, ThemeId, ThemeMode, WindowGeometry,
};
use rusqlite::Connection;

use crate::StoreError;

use super::{parse_bool, read};

pub(super) fn settings(connection: &Connection) -> Result<DesktopSettings, StoreError> {
    // SET-01 §3.4：整体读取失败必须返回错误；未知键不读入或清理，巨型值有界降级。
    let mut statement = connection.prepare(
        "SELECT key, CASE WHEN length(CAST(value AS BLOB)) <= 4096 THEN value ELSE char(0) END
        FROM app_settings WHERE key IN (
        'general.entry_mode','general.autostart','general.close_behavior','general.first_run_done',
        'hotkeys.enabled','hotkeys.show_app','hotkeys.new_task','hotkeys.new_note','hotkeys.new_journal',
        'shortcuts.open_today','shortcuts.open_calendar','shortcuts.open_notes',
        'shortcuts.open_journal','shortcuts.open_plans','shortcuts.open_settings',
        'shortcuts.new_current','shortcuts.save_current','shortcuts.close_main_window','shortcuts.toggle_edit_preview',
        'window.main_geometry','appearance.ball_position','appearance.theme','appearance.theme_id','appearance.week_starts_on',
        'appearance.density','appearance.ball_size','appearance.ball_opacity',
        'tasks.default_sort','today.show_unscheduled','today.show_completed','today.later_collapsed')",
    )?;
    let values: HashMap<String, String> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut result = DesktopSettings::default();
    result.entry_mode = read(
        &values,
        "general.entry_mode",
        result.entry_mode,
        EntryMode::parse,
    );
    result.theme = read(&values, "appearance.theme", result.theme, ThemeMode::parse);
    result.theme_id = read(
        &values,
        "appearance.theme_id",
        result.theme_id,
        ThemeId::parse,
    );
    result.week_start = read(
        &values,
        "appearance.week_starts_on",
        result.week_start,
        WeekStart::parse,
    );
    result.close_behavior = read(
        &values,
        "general.close_behavior",
        result.close_behavior,
        CloseBehavior::parse,
    );
    result.autostart = read(&values, "general.autostart", result.autostart, parse_bool);
    result.density = read(
        &values,
        "appearance.density",
        result.density,
        DisplayDensity::parse,
    );
    result.ball_size = read(&values, "appearance.ball_size", result.ball_size, |value| {
        value
            .parse::<u32>()
            .ok()
            .filter(|value| fastnote_core::is_valid_ball_size(*value))
    });
    result.ball_opacity = read(
        &values,
        "appearance.ball_opacity",
        result.ball_opacity,
        |value| {
            value
                .parse::<u32>()
                .ok()
                .filter(|value| fastnote_core::is_valid_ball_opacity(*value))
        },
    );
    result.hotkeys_enabled = read(
        &values,
        "hotkeys.enabled",
        result.hotkeys_enabled,
        parse_bool,
    );
    result.first_run_done = read(
        &values,
        "general.first_run_done",
        result.first_run_done,
        parse_bool,
    );
    for command in ShortcutCommand::ALL {
        let value = read(
            &values,
            command.key(),
            result.binding(command).to_owned(),
            |value| fastnote_core::is_valid_shortcut(command, value).then(|| value.to_owned()),
        );
        result.apply(&DesktopSetting::Shortcut(command, value));
    }
    result.geometry = read(&values, "window.main_geometry", None, |value| {
        if value.is_empty() {
            return Some(None);
        }
        serde_json::from_str::<WindowGeometry>(value)
            .ok()
            .filter(|g| g.is_valid())
            .map(Some)
    });
    result.ball_position = read(&values, "appearance.ball_position", None, |value| {
        if value.is_empty() {
            return Some(None);
        }
        serde_json::from_str::<BallPosition>(value)
            .ok()
            .filter(|p| p.is_valid())
            .map(Some)
    });
    result.today_preferences = crate::tasks::preferences::from_values(&values);
    Ok(result)
}
