use fastnote_core::{
    DesktopSetting, DesktopSettings, DisplayDensity, SettingsRepository, ShortcutCommand,
};
use fastnote_store::SqliteSettings;
use rusqlite::{params, Connection};

fn now() -> fastnote_core::DateTime<fastnote_core::Utc> {
    "2026-11-22T08:00:00Z".parse().unwrap()
}

#[test]
fn test_general_values_shortcuts_and_later_default_survive_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    let changes = [
        DesktopSetting::Density(DisplayDensity::Compact),
        DesktopSetting::Autostart(true),
        DesktopSetting::BallSize(96),
        DesktopSetting::BallOpacity(30),
        DesktopSetting::TodayLaterCollapsed(false),
        DesktopSetting::HotkeysEnabled(false),
        DesktopSetting::Shortcut(ShortcutCommand::NewTask, "Ctrl+F12".to_owned()),
        DesktopSetting::Shortcut(ShortcutCommand::NewNote, String::new()),
        DesktopSetting::Shortcut(ShortcutCommand::SaveCurrent, "Primary+Shift+K".to_owned()),
    ];
    store.save_desktop(&changes, now()).unwrap();
    let mut expected = DesktopSettings::default();
    for change in &changes {
        expected.apply(change);
    }
    assert_eq!(store.load_desktop().unwrap(), expected);
    drop(store);
    assert_eq!(
        SqliteSettings::open(&path, now())
            .unwrap()
            .load_desktop()
            .unwrap(),
        expected
    );
}

#[test]
fn test_missing_invalid_and_unknown_values_are_not_overwritten_on_read() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    let store = SqliteSettings::open(&path, now()).unwrap();
    let connection = Connection::open(&path).unwrap();
    for (key, value) in [
        ("appearance.ball_size", "49"),
        ("appearance.ball_opacity", "31"),
        ("appearance.density", "dense"),
        ("general.autostart", "yes"),
        ("shortcuts.save_current", "Primary+C"),
        ("hotkeys.new_note", "Shift+M"),
    ] {
        connection
            .execute(
                "UPDATE app_settings SET value=?2 WHERE key=?1",
                params![key, value],
            )
            .unwrap();
    }
    connection
        .execute(
            "DELETE FROM app_settings WHERE key='shortcuts.open_plans'",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO app_settings VALUES ('future.fake','preserve','2026-11-22T08:00:00Z')",
            [],
        )
        .unwrap();
    assert_eq!(store.load_desktop().unwrap(), DesktopSettings::default());
    let actual: String = connection
        .query_row(
            "SELECT value FROM app_settings WHERE key='appearance.ball_size'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(actual, "49");
}

#[test]
fn test_invalid_grid_reserved_and_cross_scope_conflicts_reject_whole_batch() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = SqliteSettings::open(&directory.path().join("fake.db"), now()).unwrap();
    for invalid in [
        DesktopSetting::BallSize(47),
        DesktopSetting::BallSize(50),
        DesktopSetting::BallOpacity(29),
        DesktopSetting::BallOpacity(99),
        DesktopSetting::Shortcut(ShortcutCommand::SaveCurrent, "Primary+C".to_owned()),
        DesktopSetting::Shortcut(ShortcutCommand::ShowApp, "Ctrl+1".to_owned()),
        DesktopSetting::Shortcut(ShortcutCommand::SaveCurrent, "Primary+N".to_owned()),
    ] {
        assert!(store
            .save_desktop(
                &[DesktopSetting::Density(DisplayDensity::Compact), invalid],
                now()
            )
            .is_err());
        assert_eq!(store.load_desktop().unwrap(), DesktopSettings::default());
    }
}

#[test]
fn test_appearance_and_task_reset_are_atomic_and_do_not_touch_other_keys() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    store
        .save_desktop(
            &[
                DesktopSetting::Density(DisplayDensity::Compact),
                DesktopSetting::BallSize(96),
                DesktopSetting::TodayLaterCollapsed(false),
                DesktopSetting::TodayShowCompleted(false),
            ],
            now(),
        )
        .unwrap();
    let connection = Connection::open(&path).unwrap();
    for (changes, reject) in [
        (
            DesktopSettings::appearance_defaults(),
            "appearance.ball_size",
        ),
        (DesktopSettings::task_defaults(), "today.later_collapsed"),
    ] {
        connection.execute_batch(&format!("CREATE TRIGGER fake_reject BEFORE UPDATE ON app_settings WHEN NEW.key='{reject}' BEGIN SELECT RAISE(ABORT,'fake'); END;")).unwrap();
        let before = store.load_desktop().unwrap();
        assert!(store.save_desktop(&changes, now()).is_err());
        assert_eq!(store.load_desktop().unwrap(), before);
        connection
            .execute_batch("DROP TRIGGER fake_reject;")
            .unwrap();
        store.save_desktop(&changes, now()).unwrap();
    }
    assert_eq!(store.load_desktop().unwrap(), DesktopSettings::default());
}

#[test]
fn test_shortcut_reset_validates_final_batch_and_failure_preserves_old_bindings() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    store
        .save_desktop(
            &[DesktopSetting::Shortcut(
                ShortcutCommand::SaveCurrent,
                "Primary+K".to_owned(),
            )],
            now(),
        )
        .unwrap();
    let connection = Connection::open(&path).unwrap();
    connection.execute_batch("CREATE TRIGGER fake_reject BEFORE UPDATE ON app_settings WHEN NEW.key='shortcuts.save_current' BEGIN SELECT RAISE(ABORT,'fake'); END;").unwrap();
    let before = store.load_desktop().unwrap();
    assert!(store
        .save_desktop(&DesktopSettings::shortcut_defaults(false), now())
        .is_err());
    assert_eq!(store.load_desktop().unwrap(), before);
    connection
        .execute_batch("DROP TRIGGER fake_reject;")
        .unwrap();
    store
        .save_desktop(&DesktopSettings::shortcut_defaults(false), now())
        .unwrap();
    assert_eq!(store.load_desktop().unwrap(), DesktopSettings::default());
}
