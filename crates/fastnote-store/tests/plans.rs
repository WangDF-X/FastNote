use fastnote_core::{DateTime, PlanId, Utc};
use fastnote_store::{PlanStoreError, SqliteSettings};

fn now() -> DateTime<Utc> {
    "2026-11-03T12:00:00Z".parse().unwrap()
}

fn id() -> PlanId {
    "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap()
}

#[test]
fn test_plan_creation_edit_archive_restore_and_delete_persist() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = dir.path().join("plans.db");
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    store
        .create_plan(id(), " 学习 ", "描述", None, None, now())
        .unwrap();
    assert_eq!(store.list_plans(false).unwrap()[0].name, "学习");
    store
        .update_plan(id(), "开发", "说明", None, None, now())
        .unwrap();
    assert!(matches!(
        store.delete_archived_plan(id()),
        Err(PlanStoreError::NotArchived)
    ));
    store.set_plan_archived(id(), true, now()).unwrap();
    assert!(store.list_plans(false).unwrap().is_empty());
    assert_eq!(store.list_plans(true).unwrap()[0].name, "开发");
    assert!(matches!(
        store.update_plan(id(), "不可编辑", "", None, None, now()),
        Err(PlanStoreError::Archived)
    ));
    store.set_plan_archived(id(), false, now()).unwrap();
    drop(store);
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    assert_eq!(store.list_plans(false).unwrap()[0].description, "说明");
    store.set_plan_archived(id(), true, now()).unwrap();
    store.delete_archived_plan(id()).unwrap();
    assert!(store.list_plans(true).unwrap().is_empty());
}

#[test]
fn test_invalid_and_missing_plan_operations_do_not_change_data() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let mut store = SqliteSettings::open(&dir.path().join("plans.db"), now()).unwrap();
    assert!(matches!(
        store.create_plan(id(), "  ", "", None, None, now()),
        Err(PlanStoreError::Invalid)
    ));
    assert!(matches!(
        store.update_plan(id(), "不存在", "", None, None, now()),
        Err(PlanStoreError::NotFound)
    ));
    assert!(matches!(
        store.set_plan_archived(id(), true, now()),
        Err(PlanStoreError::NotFound)
    ));
    assert!(matches!(
        store.delete_archived_plan(id()),
        Err(PlanStoreError::NotFound)
    ));
    assert!(store.list_plans(false).unwrap().is_empty());
}

#[test]
fn test_duplicate_and_invalid_date_updates_preserve_existing_plan() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let mut store = SqliteSettings::open(&dir.path().join("plans.db"), now()).unwrap();
    store
        .create_plan(id(), "原计划", "保留", None, None, now())
        .unwrap();
    assert!(store
        .create_plan(id(), "重复", "", None, None, now())
        .is_err());
    assert!(store
        .update_plan(
            id(),
            "错误",
            "",
            Some("2026-12-01".parse().unwrap()),
            Some("2026-11-01".parse().unwrap()),
            now()
        )
        .is_err());
    let plans = store.list_plans(false).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].name, "原计划");
    assert_eq!(plans[0].description, "保留");
}
