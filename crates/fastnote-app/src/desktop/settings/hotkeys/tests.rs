use std::collections::{HashMap, HashSet};

use super::*;
use fastnote_core::DesktopSetting;

mod journal;

#[derive(Default)]
struct FakeBackend {
    occupied: HashSet<String>,
    handles: HashMap<u32, String>,
    next: u32,
    release_failures: HashSet<u32>,
}
impl HotkeyBackend for FakeBackend {
    type Handle = u32;
    fn register(&mut self, value: &str) -> Result<u32, RegistrationError> {
        if self.occupied.contains(value) || self.handles.values().any(|v| v == value) {
            return Err(RegistrationError::Unavailable);
        }
        self.next += 1;
        self.handles.insert(self.next, value.to_owned());
        Ok(self.next)
    }
    fn unregister(&mut self, handle: &mut u32) -> Result<(), RegistrationError> {
        if self.release_failures.contains(handle) {
            return Err(RegistrationError::Release);
        }
        self.handles.remove(handle);
        Ok(())
    }
    fn id(handle: &u32) -> Option<u32> {
        Some(*handle)
    }
}

#[test]
fn test_startup_partial_success_and_internal_conflicts_do_not_override_each_other() {
    let mut backend = FakeBackend::default();
    backend.occupied.insert("Ctrl+Alt+N".to_owned());
    let mut registry = GlobalHotkeys::new(backend);
    let mut settings = DesktopSettings::default();
    registry.initialize(&settings);
    assert_eq!(
        registry.status(ShortcutCommand::ShowApp),
        RegistrationStatus::Registered
    );
    assert_eq!(
        registry.status(ShortcutCommand::NewTask),
        RegistrationStatus::Unavailable
    );
    assert!(!registry.all_failed());
    settings.show_hotkey = "Ctrl+1".to_owned();
    registry.initialize(&settings);
    assert_eq!(
        registry.status(ShortcutCommand::ShowApp),
        RegistrationStatus::Conflict(ShortcutCommand::OpenToday)
    );
}

#[test]
fn test_new_registration_keeps_old_active_until_persistence_and_failure_rolls_back() {
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    let before = DesktopSettings::default();
    registry.initialize(&before);
    let old_id = registry.active[0].unwrap();
    let mut after = before.clone();
    after.show_hotkey = "Ctrl+F12".to_owned();
    let mut prepared = registry.prepare(&before, &after, false).unwrap();
    assert_eq!(registry.action(old_id), Some(ShortcutCommand::ShowApp));
    assert_eq!(registry.action(prepared.fresh[0].unwrap()), None);
    registry.rollback(&mut prepared).unwrap();
    assert_eq!(registry.action(old_id), Some(ShortcutCommand::ShowApp));
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
}

#[test]
fn test_success_replaces_one_binding_and_clear_failure_restores_original() {
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    let before = DesktopSettings::default();
    registry.initialize(&before);
    let old_id = registry.active[0].unwrap();
    let mut after = before.clone();
    after.show_hotkey = "Ctrl+F12".to_owned();
    let mut prepared = registry.prepare(&before, &after, false).unwrap();
    registry.commit(&mut prepared).unwrap();
    assert_eq!(registry.action(old_id), None);
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
    let mut cleared = after.clone();
    cleared.show_hotkey.clear();
    let mut prepared = registry.prepare(&after, &cleared, false).unwrap();
    assert!(registry.active[0].is_none());
    registry.rollback(&mut prepared).unwrap();
    assert_eq!(
        registry.status(ShortcutCommand::ShowApp),
        RegistrationStatus::Registered
    );
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
}

#[test]
fn test_disable_rollback_and_enable_partial_results_preserve_bindings() {
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    let before = DesktopSettings::default();
    registry.initialize(&before);
    let mut disabled = before.clone();
    disabled.hotkeys_enabled = false;
    let mut prepared = registry.prepare(&before, &disabled, false).unwrap();
    assert!(registry.backend.handles.is_empty());
    registry.rollback(&mut prepared).unwrap();
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
    let mut prepared = registry.prepare(&before, &disabled, false).unwrap();
    registry.commit(&mut prepared).unwrap();
    assert_eq!(registry.bindings, bindings(&before));
    registry
        .backend
        .occupied
        .insert(before.new_task_hotkey.clone());
    let mut prepared = registry.prepare(&disabled, &before, false).unwrap();
    registry.commit(&mut prepared).unwrap();
    assert_eq!(
        registry.status(ShortcutCommand::NewTask),
        RegistrationStatus::Unavailable
    );
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT - 1);
}

#[test]
fn test_global_reset_is_all_or_nothing_and_disabled_edits_do_not_register() {
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    let before = DesktopSettings {
        show_hotkey: "Ctrl+F12".to_owned(),
        ..DesktopSettings::default()
    };
    registry.initialize(&before);
    registry
        .backend
        .occupied
        .insert("Ctrl+Alt+Space".to_owned());
    assert!(registry
        .prepare(&before, &DesktopSettings::default(), true)
        .is_err());
    assert_eq!(registry.bindings, bindings(&before));
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
    let mut disabled = before.clone();
    disabled.hotkeys_enabled = false;
    registry.initialize(&disabled);
    let mut after = disabled.clone();
    after.apply(&DesktopSetting::Shortcut(
        ShortcutCommand::ShowApp,
        "Ctrl+Alt+Space".to_owned(),
    ));
    let mut prepared = registry.prepare(&disabled, &after, false).unwrap();
    registry.commit(&mut prepared).unwrap();
    assert!(registry.backend.handles.is_empty());
}

#[test]
fn test_enable_marks_both_conflicting_globals_and_retry_after_clear_can_recover() {
    let mut before = DesktopSettings::default();
    before.hotkeys_enabled = false;
    before.show_hotkey = before.new_task_hotkey.clone();
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    registry.initialize(&before);
    let mut enabled = before.clone();
    enabled.hotkeys_enabled = true;
    let mut prepared = registry.prepare(&before, &enabled, false).unwrap();
    registry.commit(&mut prepared).unwrap();
    assert_eq!(
        registry.status(ShortcutCommand::ShowApp),
        RegistrationStatus::Conflict(ShortcutCommand::NewTask)
    );
    assert_eq!(
        registry.status(ShortcutCommand::NewTask),
        RegistrationStatus::Conflict(ShortcutCommand::ShowApp)
    );
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT - 2);
    let mut cleared = enabled.clone();
    cleared.new_task_hotkey.clear();
    let mut prepared = registry.prepare(&enabled, &cleared, false).unwrap();
    registry.commit(&mut prepared).unwrap();
    assert!(registry.retry(&cleared, ShortcutCommand::ShowApp));
    assert_eq!(
        registry.status(ShortcutCommand::ShowApp),
        RegistrationStatus::Registered
    );
    assert_eq!(
        registry.status(ShortcutCommand::NewTask),
        RegistrationStatus::Unset
    );
}

#[test]
fn test_same_unavailable_binding_can_be_edited_to_retry_without_touching_other_items() {
    let before = DesktopSettings::default();
    let mut backend = FakeBackend::default();
    backend.occupied.insert(before.new_task_hotkey.clone());
    let mut registry = GlobalHotkeys::new(backend);
    registry.initialize(&before);
    let show_id = registry.active[0];
    let note_id = registry.active[2];
    registry.backend.occupied.clear();
    let mut prepared = registry
        .prepare_binding(&before, &before, ShortcutCommand::NewTask)
        .unwrap();
    assert!(prepared.fresh[0].is_none() && prepared.fresh[2].is_none());
    registry.commit(&mut prepared).unwrap();
    assert_eq!(registry.active[0], show_id);
    assert_eq!(registry.active[2], note_id);
    assert_eq!(
        registry.status(ShortcutCommand::NewTask),
        RegistrationStatus::Registered
    );
}

#[test]
fn test_commit_release_failure_keeps_old_mapping_and_rolls_back_new_registration() {
    let before = DesktopSettings::default();
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    registry.initialize(&before);
    let old_id = registry.active[0].unwrap();
    let mut after = before.clone();
    after.show_hotkey = "Ctrl+F12".to_owned();
    let mut prepared = registry
        .prepare_binding(&before, &after, ShortcutCommand::ShowApp)
        .unwrap();
    registry.backend.release_failures.insert(old_id);
    assert_eq!(
        registry.commit(&mut prepared),
        Err(RegistrationError::Release)
    );
    registry.rollback(&mut prepared).unwrap();
    assert_eq!(registry.action(old_id), Some(ShortcutCommand::ShowApp));
    assert_eq!(registry.bindings, bindings(&before));
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
}

#[test]
fn test_reset_partial_release_failure_restores_every_old_binding() {
    let before = DesktopSettings {
        show_hotkey: "Ctrl+F12".to_owned(),
        ..DesktopSettings::default()
    };
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    registry.initialize(&before);
    registry
        .backend
        .release_failures
        .insert(registry.active[1].unwrap());
    assert!(matches!(
        registry.prepare(&before, &DesktopSettings::default(), true),
        Err(RegistrationError::Release)
    ));
    assert_eq!(registry.bindings, bindings(&before));
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
    for command in ShortcutCommand::GLOBAL {
        assert_eq!(registry.status(command), RegistrationStatus::Registered);
    }
}

#[test]
fn test_failed_rollback_keeps_stray_owned_but_inactive_until_a_later_retry_releases_it() {
    let before = DesktopSettings::default();
    let mut registry = GlobalHotkeys::new(FakeBackend::default());
    registry.initialize(&before);
    let old_id = registry.active[0].unwrap();
    let mut after = before.clone();
    after.show_hotkey = "Ctrl+F12".to_owned();
    let mut prepared = registry
        .prepare_binding(&before, &after, ShortcutCommand::ShowApp)
        .unwrap();
    let new_id = prepared.fresh[0].unwrap();
    registry.backend.release_failures.insert(new_id);
    assert_eq!(
        registry.rollback(&mut prepared),
        Err(RegistrationError::Rollback)
    );
    assert_eq!(registry.action(new_id), None);
    assert_eq!(registry.action(old_id), Some(ShortcutCommand::ShowApp));
    assert!(matches!(
        registry.prepare(&before, &after, false),
        Err(RegistrationError::Release)
    ));
    registry.backend.release_failures.clear();
    let mut prepared = registry
        .prepare_binding(&before, &after, ShortcutCommand::ShowApp)
        .unwrap();
    registry.commit(&mut prepared).unwrap();
    assert!(registry.strays.is_empty());
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT);
}

#[test]
fn test_all_failed_banner_and_restore_failure_report_real_registration_state() {
    let before = DesktopSettings::default();
    let mut backend = FakeBackend::default();
    backend.occupied.extend(bindings(&before));
    let mut registry = GlobalHotkeys::new(backend);
    registry.initialize(&before);
    assert!(registry.all_failed());
    registry.backend.occupied.remove(&before.show_hotkey);
    assert!(registry.retry(&before, ShortcutCommand::ShowApp));
    assert!(!registry.all_failed());
    let mut old = before.clone();
    old.show_hotkey = "Ctrl+F12".to_owned();
    registry.backend.occupied.clear();
    registry.initialize(&old);
    registry.backend.occupied.insert(old.show_hotkey.clone());
    registry.backend.occupied.insert(before.show_hotkey.clone());
    assert!(matches!(
        registry.prepare(&old, &before, true),
        Err(RegistrationError::Rollback)
    ));
    assert_eq!(
        registry.status(ShortcutCommand::ShowApp),
        RegistrationStatus::Unavailable
    );
    assert_eq!(registry.bindings, bindings(&old));
    assert_eq!(registry.backend.handles.len(), GLOBAL_COUNT - 1);
}
