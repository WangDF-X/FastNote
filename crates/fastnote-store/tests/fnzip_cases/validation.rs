use std::fs;

use fastnote_store::data::{managed_backup_path, DataError, DataErrorCode, DataTaskControl};

use super::support::*;

fn rejected(
    entry: &str,
    edit: impl FnOnce(&mut serde_json::Value),
    code: DataErrorCode,
) -> DataError {
    let mut fixture = seed();
    let info = export(&mut fixture);
    let before = table(&fixture.external(), "notes");
    let revision = fixture.store.data_revision().unwrap();
    edit_json(&info.path, entry, edit);
    let error = fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .err()
        .unwrap();
    assert_eq!(error.code(), code);
    assert_eq!(fixture.store.data_revision().unwrap(), revision);
    assert_eq!(table(&fixture.external(), "notes"), before);
    assert!(!managed_backup_path(&fixture.path).exists());
    assert!(temporary(fixture.root.path()).is_empty());
    error
}

#[test]
fn test_future_and_unreleased_old_versions_are_rejected_without_touching_current_data() {
    for version in [0, 2, u32::MAX] {
        rejected(
            "manifest.json",
            |json| json["format_version"] = version.into(),
            DataErrorCode::ImportVersion,
        );
    }
}

#[test]
fn test_validation_locations_keep_only_entity_labels_and_canonical_anonymous_ids() {
    let error = rejected(
        "manifest.json",
        |json| json["notes"][0]["name"] = "NUL.md".into(),
        DataErrorCode::ImportValidation,
    );
    assert_eq!(
        error.validation_location(),
        Some(("小记", "019a0fff-aaaa-7000-8000-000000000005"))
    );
    assert!(!error.to_string().contains("NUL.md"));
    let error = rejected(
        "data/tasks.json",
        |json| json[0]["id"] = "not an ID or user content".into(),
        DataErrorCode::ImportValidation,
    );
    assert_eq!(error.validation_location(), Some(("任务", "")));
    assert!(!error.to_string().contains("user content"));
}

#[test]
fn test_manifest_counts_unknown_fields_dates_and_resource_references_are_strict() {
    rejected(
        "manifest.json",
        |json| json["counts"]["tasks"] = 99.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["unknown_field"] = true.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["counts"]["unknown_count"] = 1.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["notes"][0]["path"] = "notes/假文件夹/missing.md".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["notes"][0]["folder_id"] = "019a0fff-aaaa-7000-8000-000000000099".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["journals"][0]["entry_date"] = "2026-02-30".into(),
        DataErrorCode::ImportValidation,
    );
}

#[test]
fn test_duplicate_ids_noncanonical_ids_invalid_fields_and_task_parent_cycles_are_rejected() {
    rejected(
        "data/tasks.json",
        |json| json[1]["id"] = json[0]["id"].clone(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["id"] = "not an ID or user content".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["id"] = json[0]["id"].as_str().unwrap().to_uppercase().into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["status"] = "waiting".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["priority"] = 4.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["sort_order"] = 0.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["parent_id"] = json[0]["id"].clone(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| {
            json[0]["parent_id"] = json[1]["id"].clone();
            json[1]["parent_id"] = json[0]["id"].clone();
        },
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["start_time"] = "09:00:01".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[0]["status"] = "done".into(),
        DataErrorCode::ImportValidation,
    );
}

#[test]
fn test_dependency_self_ancestor_cycle_and_missing_owner_are_rejected() {
    rejected(
        "data/dependencies.json",
        |json| json[0]["depends_on_task_id"] = json[0]["task_id"].clone(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/dependencies.json",
        |json| json[0]["task_id"] = "019a0fff-aaaa-7000-8000-000000000099".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/tasks.json",
        |json| json[1]["parent_id"] = json[0]["id"].clone(),
        DataErrorCode::ImportValidation,
    );
    let mut fixture = seed();
    let info = export(&mut fixture);
    edit_json(&info.path, "data/dependencies.json", |json| {
        let mut reverse = json[0].clone();
        reverse["task_id"] = json[0]["depends_on_task_id"].clone();
        reverse["depends_on_task_id"] = json[0]["task_id"].clone();
        json.as_array_mut().unwrap().push(reverse);
    });
    edit_json(&info.path, "manifest.json", |json| {
        json["counts"]["task_dependencies"] = 2.into()
    });
    assert!(fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .is_err());
    assert!(!managed_backup_path(&fixture.path).exists());
}

#[test]
fn test_folder_cycles_bad_names_cross_entity_ids_and_duplicate_dates_are_rejected() {
    rejected(
        "manifest.json",
        |json| json["note_folders"][0]["parent_id"] = json["note_folders"][0]["id"].clone(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["notes"][0]["name"] = "NUL.md".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["notes"][0]["id"] = "019a0fff-aaaa-7000-8000-000000000002".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| {
            let mut duplicate = json["journals"][0].clone();
            duplicate["id"] = "019a0fff-aaaa-7000-8000-000000000099".into();
            json["journals"].as_array_mut().unwrap().push(duplicate);
            json["counts"]["journals"] = 2.into();
        },
        DataErrorCode::ImportValidation,
    );
}

#[test]
fn test_attachment_type_dimensions_size_and_daily_quantity_are_checked_before_backup() {
    rejected(
        "manifest.json",
        |json| json["attachments"][0]["media_type"] = "image/gif".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["attachments"][0]["width"] = 0.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["attachments"][0]["width"] = 4_000_001.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["attachments"][0]["width"] = 11.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| json["attachments"][0]["byte_size"] = 1.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "manifest.json",
        |json| {
            let base = json["attachments"][0].clone();
            for number in 1..=20 {
                let mut image = base.clone();
                image["id"] = format!("019a0fff-aaaa-7000-8000-{:012x}", number + 100).into();
                image["position"] = number.into();
                json["attachments"].as_array_mut().unwrap().push(image);
            }
            json["counts"]["journal_attachments"] = 21.into();
        },
        DataErrorCode::ImportValidation,
    );
}

#[test]
fn test_reminders_and_shortcuts_validate_internal_rules_without_system_registration() {
    rejected(
        "data/reminders.json",
        |json| json["rules"][0]["local_time"] = "25:00".into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/reminders.json",
        |json| json["rules"][0]["revision"] = 0.into(),
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/reminders.json",
        |json| json["rules"][0]["task_id"] = serde_json::Value::Null,
        DataErrorCode::ImportValidation,
    );
    rejected(
        "data/reminders.json",
        |json| json["deliveries"][0]["outcome"] = "unknown".into(),
        DataErrorCode::ImportValidation,
    );
    for (key, value) in [
        ("hotkeys.new_task", "Ctrl+Alt+Space"),
        ("shortcuts.save_current", "Primary+V"),
        ("appearance.ball_size", "048"),
        ("appearance.theme", "rainbow"),
        ("appearance.theme_id", "rainbow"),
    ] {
        rejected(
            "data/settings.json",
            |json| {
                json.as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|setting| setting["key"] == key)
                    .unwrap()["value"] = value.into();
            },
            DataErrorCode::ImportValidation,
        );
    }
    rejected(
        "data/settings.json",
        |json| {
            let duplicate = json[0].clone();
            json.as_array_mut().unwrap().push(duplicate);
        },
        DataErrorCode::ImportValidation,
    );
}

#[test]
fn test_missing_unreferenced_files_corrupt_png_and_duplicate_json_keys_fail_before_backup() {
    for case in 0..4 {
        let mut fixture = seed();
        let info = export(&mut fixture);
        let mut files = payloads(&info.path);
        match case {
            0 => files.retain(|(path, _)| !path.ends_with(".md")),
            1 => files.push(("notes/unreferenced.md".into(), Vec::new())),
            2 => {
                let bytes = &mut files
                    .iter_mut()
                    .find(|(path, _)| path.ends_with(".png"))
                    .unwrap()
                    .1;
                let data = bytes.windows(4).position(|part| part == b"IDAT").unwrap() + 4;
                bytes[data] ^= 1;
            }
            _ => {
                files
                    .iter_mut()
                    .find(|(path, _)| path == "data/reminders.json")
                    .unwrap()
                    .1 = b"{\"rules\":[],\"rules\":[],\"deliveries\":[]}".to_vec()
            }
        }
        write(&info.path, files);
        assert!(fixture
            .store
            .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
            .is_err());
        assert!(!managed_backup_path(&fixture.path).exists());
        assert!(temporary(fixture.root.path()).is_empty());
    }
    let fixture = Fixture::new();
    let path = fixture.root.path().join("fake.txt");
    fs::write(&path, b"{}").unwrap();
    assert_eq!(
        fixture
            .store
            .prepare_import(&path, processor, &mut DataTaskControl::silent())
            .err()
            .unwrap()
            .code(),
        DataErrorCode::ImportFormat
    );
}
