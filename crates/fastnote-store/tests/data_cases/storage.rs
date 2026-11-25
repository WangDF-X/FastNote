use std::fs;

use fastnote_core::{JournalRepository, NoteRepository, Task, TaskPatch, TaskRepository};

use super::support::{now, Fixture, NOTE, TASK};

#[test]
fn test_usage_counts_physical_files_once_utf8_text_and_original_plus_thumbnail() {
    let fixture = Fixture::new();
    fixture.seed();
    let usage = fixture.store.storage_usage(&fixture.path);
    let expected_physical: u64 = ["", "-wal", "-shm"]
        .into_iter()
        .map(|suffix| {
            fs::metadata(format!("{}{suffix}", fixture.path.display()))
                .map(|file| file.len())
                .unwrap_or(0)
        })
        .sum();
    let expected_text = [
        "假任务",
        "假任务正文",
        "假前置",
        "假描述",
        "假小记正文",
        "假日记正文",
    ]
    .iter()
    .map(|text| text.len() as u64)
    .sum::<u64>();
    assert_eq!(usage.database_bytes, Some(expected_physical));
    assert_eq!((usage.image_count, usage.image_bytes), (Some(1), Some(11)));
    assert_eq!(usage.text_bytes, Some(expected_text));
    assert_eq!(
        usage.other_bytes,
        Some(expected_physical.saturating_sub(expected_text + 11))
    );
    assert!(usage.available_bytes.is_some());
    assert_eq!(usage.directory, fixture.root.path());
}

#[test]
fn test_one_failed_statistic_does_not_hide_other_rows_or_block_writes() {
    let mut fixture = Fixture::new();
    fixture.seed();
    fixture
        .external()
        .execute_batch("ALTER TABLE journal_attachments RENAME TO fake_unavailable_images;")
        .unwrap();
    let usage = fixture.store.storage_usage(&fixture.path);
    assert_eq!(usage.image_count, None);
    assert!(usage.database_bytes.is_some() && usage.text_bytes.is_some());
    assert_eq!(usage.other_bytes, None);
    let task = Task::new(
        "019a0fff-aaaa-7000-8000-000000000099".parse().unwrap(),
        "仍能保存的假任务".to_owned(),
        now(),
    )
    .unwrap();
    fixture.store.insert_task(&task).unwrap();
}

#[test]
fn test_equal_size_task_updates_and_deletion_advance_revision_but_reads_do_not() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let first = fixture
        .store
        .task_detail(TASK.parse().unwrap())
        .unwrap()
        .unwrap()
        .task;
    let revision = fixture.store.data_revision().unwrap();
    let next = first
        .patched(
            &TaskPatch {
                title: Some("新任务".to_owned()),
                ..Default::default()
            },
            now(),
        )
        .unwrap();
    assert_eq!(next.title.len(), first.title.len());
    fixture.store.replace_task(&first, &next).unwrap();
    assert_eq!(fixture.store.data_revision().unwrap(), revision + 1);
    assert!(fixture.store.replace_task(&first, &next).is_err());
    assert_eq!(fixture.store.data_revision().unwrap(), revision + 1);
    fixture.store.delete_task(next.id, true).unwrap();
    assert_eq!(fixture.store.data_revision().unwrap(), revision + 2);
    fixture.store.storage_usage(&fixture.path);
    fixture.store.backup_inventory().unwrap();
    assert_eq!(fixture.store.data_revision().unwrap(), revision + 2);
}

#[test]
fn test_revision_failure_rolls_back_successful_business_sql_in_the_same_transaction() {
    let mut fixture = Fixture::new();
    fixture.seed();
    fixture.external().execute_batch("CREATE TRIGGER reject_fake_revision BEFORE UPDATE ON app_meta WHEN NEW.key='data_revision' BEGIN SELECT RAISE(ABORT,'fake constraint'); END;").unwrap();
    let first = fixture
        .store
        .task_detail(TASK.parse().unwrap())
        .unwrap()
        .unwrap()
        .task;
    let next = first
        .patched(
            &TaskPatch {
                title: Some("不能提交的假任务".to_owned()),
                ..Default::default()
            },
            now(),
        )
        .unwrap();
    assert!(fixture.store.replace_task(&first, &next).is_err());
    assert_eq!(
        fixture.store.task_detail(first.id).unwrap().unwrap().task,
        first
    );
    assert_eq!(fixture.store.data_revision().unwrap(), 7);
}

#[test]
fn test_note_journal_and_image_writes_share_revision_and_failed_writes_do_not_advance_it() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let note = fixture
        .store
        .note_detail(NOTE.parse().unwrap())
        .unwrap()
        .unwrap()
        .note;
    let next = note.with_content("新小记正文".to_owned(), now()).unwrap();
    fixture.store.replace_note(&note, &next).unwrap();
    assert_eq!(fixture.store.data_revision().unwrap(), 8);
    let date = now().date_naive();
    let entry = fixture.store.journal_entry(date).unwrap().unwrap();
    fixture
        .store
        .save_journal_entry(date, "新日记正文", Some(entry.updated_at), now())
        .unwrap();
    assert_eq!(fixture.store.data_revision().unwrap(), 9);
    let entry = fixture.store.journal_entry(date).unwrap().unwrap();
    fixture
        .store
        .save_journal_entry(date, &entry.content, Some(entry.updated_at), now())
        .unwrap();
    assert_eq!(fixture.store.data_revision().unwrap(), 9);
    let attachment = fixture.store.journal_attachments(date).unwrap()[0]
        .id
        .clone();
    fixture
        .store
        .remove_journal_attachment(&attachment)
        .unwrap();
    assert_eq!(fixture.store.data_revision().unwrap(), 10);
    assert!(fixture
        .store
        .remove_journal_attachment(&attachment)
        .is_err());
    assert_eq!(fixture.store.data_revision().unwrap(), 10);
}
