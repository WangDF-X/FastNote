use fastnote_core::{
    DesktopSetting, DesktopSettings, DisplayDensity, SettingsRepository, ShortcutCommand,
};
use fastnote_store::SqliteSettings;
use rusqlite::{params, Connection, OptionalExtension};

fn now() -> fastnote_core::DateTime<fastnote_core::Utc> {
    "2026-11-22T08:00:00Z".parse().unwrap()
}

fn value(connection: &Connection, key: &str) -> Option<String> {
    connection
        .query_row(
            "SELECT value FROM app_settings WHERE key=?1",
            [key],
            |row| row.get(0),
        )
        .optional()
        .unwrap()
}

fn rows(connection: &Connection) -> Vec<(String, String, String)> {
    connection
        .prepare("SELECT key,value,updated_at FROM app_settings ORDER BY key")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn test_fresh_database_persists_note_q_and_journal_j_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    let store = SqliteSettings::open(&path, now()).unwrap();
    assert_eq!(store.load_desktop().unwrap(), DesktopSettings::default());
    let connection = Connection::open(&path).unwrap();
    assert_eq!(
        value(&connection, "hotkeys.new_note").as_deref(),
        Some("Ctrl+Alt+Q")
    );
    assert_eq!(
        value(&connection, "hotkeys.new_journal").as_deref(),
        Some("Ctrl+Alt+J")
    );
}

#[test]
fn test_missing_journal_and_legacy_custom_or_cleared_note_bindings_are_not_rewritten() {
    for note in ["Ctrl+Alt+M", "Ctrl+Alt+Shift+Q", ""] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("fake.db");
        let store = SqliteSettings::open(&path, now()).unwrap();
        let connection = Connection::open(&path).unwrap();
        connection
            .execute(
                "UPDATE app_settings SET value=?1 WHERE key='hotkeys.new_note'",
                [note],
            )
            .unwrap();
        connection
            .execute(
                "DELETE FROM app_settings WHERE key='hotkeys.new_journal'",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO app_settings VALUES('future.fake','preserve','2026-11-22T08:00:00Z')",
                [],
            )
            .unwrap();
        let before = rows(&connection);
        let settings = store.load_desktop().unwrap();
        assert_eq!(settings.new_note_hotkey, note);
        assert_eq!(settings.new_journal_hotkey, "Ctrl+Alt+J");
        assert_eq!(rows(&connection), before);
        drop(store);
        let reopened = SqliteSettings::open(&path, now()).unwrap();
        assert_eq!(reopened.load_desktop().unwrap(), settings);
        assert_eq!(rows(&connection), before);
        assert_eq!(value(&connection, "hotkeys.new_journal"), None);
    }
}

#[test]
fn test_journal_shortcut_custom_value_and_clear_survive_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    for binding in ["Ctrl+F11", ""] {
        let mut store = SqliteSettings::open(&path, now()).unwrap();
        store
            .save_desktop(
                &[
                    DesktopSetting::Shortcut(ShortcutCommand::NewJournal, binding.to_owned()),
                    DesktopSetting::HotkeysEnabled(false),
                ],
                now(),
            )
            .unwrap();
        drop(store);
        let settings = SqliteSettings::open(&path, now())
            .unwrap()
            .load_desktop()
            .unwrap();
        assert_eq!(settings.new_journal_hotkey, binding);
        assert!(!settings.hotkeys_enabled);
        assert_eq!(settings.new_note_hotkey, "Ctrl+Alt+Q");
    }
}

#[test]
fn test_journal_global_and_local_conflicts_leave_the_entire_settings_batch_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    let connection = Connection::open(&path).unwrap();
    let before = rows(&connection);
    for (command, binding) in [
        (ShortcutCommand::NewJournal, "Ctrl+Alt+N"),
        (ShortcutCommand::NewJournal, "Ctrl+1"),
        (ShortcutCommand::SaveCurrent, "Primary+Alt+J"),
    ] {
        assert!(store
            .save_desktop(
                &[
                    DesktopSetting::Density(DisplayDensity::Compact),
                    DesktopSetting::Shortcut(command, binding.to_owned()),
                ],
                now()
            )
            .is_err());
        assert_eq!(rows(&connection), before);
        assert_eq!(store.load_desktop().unwrap(), DesktopSettings::default());
    }
}

#[test]
fn test_last_global_journal_write_failure_rolls_back_all_four_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fake.db");
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    let changes = [
        DesktopSetting::Shortcut(ShortcutCommand::ShowApp, "Ctrl+F12".to_owned()),
        DesktopSetting::Shortcut(ShortcutCommand::NewTask, "Ctrl+Alt+Shift+N".to_owned()),
        DesktopSetting::Shortcut(ShortcutCommand::NewNote, "Ctrl+Alt+M".to_owned()),
        DesktopSetting::Shortcut(ShortcutCommand::NewJournal, "Ctrl+F11".to_owned()),
        DesktopSetting::Shortcut(ShortcutCommand::SaveCurrent, "Primary+K".to_owned()),
        DesktopSetting::Density(DisplayDensity::Compact),
        DesktopSetting::HotkeysEnabled(false),
    ];
    store.save_desktop(&changes, now()).unwrap();
    let before_settings = store.load_desktop().unwrap();
    let connection = Connection::open(&path).unwrap();
    let before = rows(&connection);
    connection.execute_batch("CREATE TRIGGER fake_reject BEFORE UPDATE ON app_settings WHEN NEW.key='hotkeys.new_journal' BEGIN SELECT RAISE(ABORT,'fake'); END;").unwrap();
    let defaults = DesktopSettings::shortcut_defaults(true);
    assert_eq!(defaults.len(), 4);
    assert!(store.save_desktop(&defaults, now()).is_err());
    assert_eq!(rows(&connection), before);
    assert_eq!(store.load_desktop().unwrap(), before_settings);
    connection
        .execute_batch("DROP TRIGGER fake_reject;")
        .unwrap();
    store.save_desktop(&defaults, now()).unwrap();
    let mut expected = before_settings;
    for change in defaults {
        expected.apply(&change);
    }
    assert_eq!(store.load_desktop().unwrap(), expected);
    let note: String = connection
        .query_row(
            "SELECT value FROM app_settings WHERE key=?1",
            params!["hotkeys.new_note"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(note, "Ctrl+Alt+Q");
}
