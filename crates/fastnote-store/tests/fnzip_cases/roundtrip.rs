use std::fs;

use fastnote_core::SettingsRepository;
use fastnote_store::data::{
    install_database, managed_backup_path, prepare_restore_baseline, DataTaskControl,
};
use fastnote_store::SqliteSettings;
use rusqlite::params;

use super::support::*;

#[test]
fn test_complete_roundtrip_preserves_records_markdown_originals_and_portable_settings() {
    let mut source = seed();
    let source_connection = source.external();
    source_connection
        .execute(
            "UPDATE notes SET content=?1",
            ["# 假 Markdown\r\n\n**逐字** `源码`\n末尾  "],
        )
        .unwrap();
    device_setting(&source_connection, "appearance.theme", "dark");
    device_setting(&source_connection, "appearance.theme_id", "violet");
    let info = export(&mut source);
    assert_eq!(info.format_version, 1);
    assert!(info.archive_bytes.unwrap() > 0);
    let mut target = Fixture::new();
    let preparation = target
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(preparation.info.counts, info.counts);
    assert!(!managed_backup_path(&target.path).exists());
    let built = target
        .store
        .build_import(
            preparation,
            now(),
            processor,
            &mut DataTaskControl::silent(),
        )
        .unwrap();
    let built = prepare_restore_baseline(
        built,
        now(),
        now().naive_utc(),
        utc,
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    let mut store = Some(target.store);
    install_database(
        &mut store,
        built,
        &target.path,
        now(),
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    assert!(store.is_none());
    let reopened = SqliteSettings::open(&target.path, now()).unwrap();
    assert!(reopened.data_replaced_on_open() && reopened.imported_on_open());
    assert!(reopened.load_desktop().unwrap().theme.is_dark(false));
    assert_eq!(
        reopened.load_desktop().unwrap().theme_id,
        fastnote_core::ThemeId::Violet
    );
    let connection = rusqlite::Connection::open(&target.path).unwrap();
    for name in [
        "plans",
        "tasks",
        "task_dependencies",
        "note_folders",
        "notes",
        "journal_entries",
        "reminder_deliveries",
    ] {
        assert_eq!(
            table(&source_connection, name),
            table(&connection, name),
            "{name}"
        );
    }
    assert_eq!(
        portable_values(&source_connection),
        portable_values(&connection)
    );
    let bytes: Vec<u8> = connection
        .query_row("SELECT bytes FROM journal_attachment_data", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(bytes, png());
    let thumbnail: Vec<u8> = connection
        .query_row("SELECT thumbnail FROM journal_attachment_data", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(thumbnail, vec![0xff, 0xd8, 0xff, 3, 2, 1]);
    assert!(reopened.data_revision().unwrap() > 0);
    assert!(temporary(source.root.path()).is_empty());
    assert!(temporary(target.root.path()).is_empty());
}

#[test]
fn test_empty_data_empty_notes_and_image_only_journals_are_valid() {
    let mut empty = Fixture::new();
    let info = export(&mut empty);
    assert_eq!(info.counts.tasks, 0);
    let prepared = empty
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    prepared.discard().unwrap();
    let mut fixture = seed();
    fixture
        .external()
        .execute_batch("UPDATE notes SET content=''; UPDATE journal_entries SET content='';")
        .unwrap();
    let info = export(&mut fixture);
    let files = payloads(&info.path);
    assert_eq!(
        files
            .iter()
            .filter(|(path, bytes)| path.ends_with(".md") && bytes.is_empty())
            .count(),
        2
    );
    let prepared = fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    fixture
        .store
        .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
}

#[test]
fn test_export_uses_the_frozen_preview_snapshot_and_never_overwrites_existing_files() {
    let mut fixture = seed();
    let path = fixture.root.path().join("same.fnzip");
    fs::write(&path, b"existing user file").unwrap();
    let prepared = fixture
        .store
        .prepare_export(&path, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    assert_ne!(prepared.info.path, path);
    fixture
        .external()
        .execute_batch("UPDATE notes SET content='预览之后的变化';")
        .unwrap();
    let info = fixture
        .store
        .finish_export(prepared, processor, &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"existing user file");
    assert!(payloads(&info.path)
        .iter()
        .any(|(path, bytes)| path.ends_with(".md") && bytes == "假小记正文".as_bytes()));
}

#[test]
fn test_previews_are_discardable_and_owned_sources_are_pinned_read_only() {
    let mut fixture = seed();
    let info = export(&mut fixture);
    let prepared = fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    let staged = temporary(fixture.root.path());
    assert_eq!(staged.len(), 1);
    assert!(fs::write(&staged[0], b"replacement").is_err());
    fs::write(&info.path, b"replaced external file").unwrap();
    let target = fixture
        .store
        .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(
        table(&fixture.external(), "notes"),
        table(&rusqlite::Connection::open(&target).unwrap(), "notes")
    );
    drop(target);
    assert!(temporary(fixture.root.path()).is_empty());
    let prepared = fixture
        .store
        .prepare_export(&info.path, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    drop(prepared); // 字段释放顺序也必须先解除 pin 再删除 TempPath。
    assert!(temporary(fixture.root.path()).is_empty());
}

#[test]
fn test_nfc_case_extension_and_long_component_collisions_change_only_archive_paths() {
    let mut fixture = seed();
    let connection = fixture.external();
    for (number, name) in [
        (10, "é".to_owned()),
        (11, "e\u{301}".to_owned()),
        (12, "文件".to_owned()),
        (13, "文件.md".to_owned()),
        (14, "长".repeat(255)),
    ] {
        connection
            .execute(
                "INSERT INTO notes(id,name,content,created_at,updated_at) VALUES(?1,?2,'',?3,?3)",
                params![
                    format!("019a0fff-aaaa-7000-8000-{number:012x}"),
                    name,
                    now().to_rfc3339()
                ],
            )
            .unwrap();
    }
    let info = export(&mut fixture);
    let files = payloads(&info.path);
    assert!(files.iter().any(|(path, _)| path.contains('~')));
    let prepared = fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    let built = fixture
        .store
        .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(
        table(&connection, "notes"),
        table(&rusqlite::Connection::open(&built).unwrap(), "notes")
    );
}

#[test]
fn test_import_preserves_target_device_values_unknown_keys_are_ignored_and_preimport_survives() {
    let mut source = seed();
    let info = export(&mut source);
    edit_json(&info.path, "data/settings.json", |settings| {
        settings.as_array_mut().unwrap().push(serde_json::json!({"key":"unknown.setting","value":"ignore","updated_at":now().to_rfc3339()}));
        settings.as_array_mut().unwrap().push(serde_json::json!({"key":"general.autostart","value":"true","updated_at":now().to_rfc3339()}));
    });
    let mut target = seed();
    let connection = target.external();
    for (key, value) in [
        ("general.autostart", "false"),
        ("general.first_run_done", "true"),
        ("appearance.ball_position", ""),
        ("window.main_geometry", ""),
        ("data.manual_backup_notice_ack", "true"),
        ("data.full_export_notice_ack", "false"),
    ] {
        device_setting(&connection, key, value);
    }
    let before = target.store.data_revision().unwrap();
    let prepared = target
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(prepared.info.ignored_settings, 2);
    let built = target
        .store
        .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    let built_connection = rusqlite::Connection::open(&built).unwrap();
    assert_eq!(
        meta(&built_connection, "managed_backup_kind").as_deref(),
        Some("pre_import")
    );
    assert!(
        meta(&built_connection, "data_revision")
            .unwrap()
            .parse::<u64>()
            .unwrap()
            > before
    );
    for key in [
        "general.autostart",
        "general.first_run_done",
        "appearance.ball_position",
        "window.main_geometry",
        "data.backup_dir",
        "data.manual_backup_notice_ack",
        "data.full_export_notice_ack",
    ] {
        let value = |connection: &rusqlite::Connection| {
            connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key=?1",
                    [key],
                    |row| row.get::<_, String>(0),
                )
                .unwrap()
        };
        assert_eq!(value(&connection), value(&built_connection), "{key}");
    }
    assert_eq!(
        built_connection
            .query_row(
                "SELECT count(*) FROM app_settings WHERE key='unknown.setting'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        fastnote_store::data::inspect_backup(&managed_backup_path(&target.path))
            .unwrap()
            .kind,
        fastnote_core::data::BackupKind::PreImport
    );
}
