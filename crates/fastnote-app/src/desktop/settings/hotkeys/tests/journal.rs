use super::*;

#[test]
fn test_journal_occupancy_and_retry_preserve_other_three_active_handles() {
    let settings = DesktopSettings::default();
    let mut backend = FakeBackend::default();
    backend.occupied.insert(settings.new_journal_hotkey.clone());
    let mut registry = GlobalHotkeys::new(backend);
    registry.initialize(&settings);
    let before: Vec<_> = registry.active[..3].to_vec();
    assert_eq!(
        registry.status(ShortcutCommand::NewJournal),
        RegistrationStatus::Unavailable
    );
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT - 1);
    assert!(!registry.all_failed());
    registry.backend.occupied.clear();
    assert!(registry.retry(&settings, ShortcutCommand::NewJournal));
    assert_eq!(registry.active[..3], before);
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
    let id = registry.active[ShortcutCommand::NewJournal.index()].unwrap();
    assert_eq!(registry.action(id), Some(ShortcutCommand::NewJournal));
}

#[test]
fn test_journal_edit_is_inactive_until_commit_and_clear_failure_restores_old_binding() {
    let before = DesktopSettings::default();
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    registry.initialize(&before);
    let index = ShortcutCommand::NewJournal.index();
    let old_id = registry.active[index].unwrap();
    let mut after = before.clone();
    after.new_journal_hotkey = "Ctrl+F11".to_owned();
    let mut prepared = registry
        .prepare_binding(&before, &after, ShortcutCommand::NewJournal)
        .unwrap();
    let new_id = prepared.fresh[index].unwrap();
    assert_eq!(registry.action(new_id), None);
    assert_eq!(registry.action(old_id), Some(ShortcutCommand::NewJournal));
    registry.commit(&mut prepared).unwrap();
    assert_eq!(registry.action(new_id), Some(ShortcutCommand::NewJournal));
    assert_eq!(registry.action(old_id), None);
    let mut cleared = after.clone();
    cleared.new_journal_hotkey.clear();
    let mut prepared = registry
        .prepare_binding(&after, &cleared, ShortcutCommand::NewJournal)
        .unwrap();
    assert!(registry.active[index].is_none());
    registry.rollback(&mut prepared).unwrap();
    assert_eq!(registry.bindings, bindings(&after));
    assert_eq!(
        registry.status(ShortcutCommand::NewJournal),
        RegistrationStatus::Registered
    );
    let mut prepared = registry
        .prepare_binding(&after, &cleared, ShortcutCommand::NewJournal)
        .unwrap();
    registry.commit(&mut prepared).unwrap();
    assert_eq!(
        registry.status(ShortcutCommand::NewJournal),
        RegistrationStatus::Unset
    );
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT - 1);
}

#[test]
fn test_four_item_reset_failure_at_journal_rolls_back_every_old_binding() {
    let before = DesktopSettings {
        show_hotkey: "Ctrl+F12".to_owned(),
        new_task_hotkey: "Ctrl+Alt+Shift+N".to_owned(),
        new_note_hotkey: "Ctrl+Alt+M".to_owned(),
        new_journal_hotkey: "Ctrl+F11".to_owned(),
        ..DesktopSettings::default()
    };
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    registry.initialize(&before);
    registry
        .backend
        .occupied
        .insert(ShortcutCommand::NewJournal.default_binding().to_owned());
    assert!(registry
        .prepare(&before, &DesktopSettings::default(), true)
        .is_err());
    assert_eq!(registry.bindings, bindings(&before));
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
    for command in ShortcutCommand::GLOBAL {
        assert_eq!(registry.status(command), RegistrationStatus::Registered);
    }
    assert!(registry.strays.is_empty());
}
