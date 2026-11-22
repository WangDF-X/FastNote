use super::*;
use crate::DesktopSettings;

#[test]
fn test_defaults_are_valid_unique_and_use_only_registered_commands() {
    let settings = DesktopSettings::default();
    for command in ShortcutCommand::ALL {
        assert_eq!(ShortcutCommand::from_key(command.key()), Some(command));
        assert_eq!(settings.binding(command), command.default_binding());
        assert_eq!(
            validate_shortcut(&settings, command, settings.binding(command)),
            Ok(())
        );
        assert!(validate_shortcut(&settings, command, "").is_ok());
    }
    assert_eq!(ShortcutCommand::from_key("shortcuts.delete"), None);
}

#[test]
fn test_four_global_commands_and_local_groups_have_aligned_unique_indices() {
    let grouped: Vec<_> = ShortcutCommand::GLOBAL
        .into_iter()
        .chain(ShortcutCommand::NAVIGATION)
        .chain(ShortcutCommand::OPERATIONS)
        .collect();
    assert_eq!(grouped, ShortcutCommand::ALL);
    assert_eq!(ShortcutCommand::GLOBAL.len(), 4);
    assert_eq!(ShortcutCommand::NAVIGATION.len(), 6);
    assert_eq!(ShortcutCommand::OPERATIONS.len(), 4);
    for (index, command) in ShortcutCommand::ALL.into_iter().enumerate() {
        assert_eq!(command.index(), index);
        assert_eq!(
            command.is_global(),
            ShortcutCommand::GLOBAL.contains(&command)
        );
    }
    let settings = DesktopSettings::default();
    assert_eq!(settings.new_note_hotkey, "Ctrl+Alt+Q");
    assert_eq!(settings.new_journal_hotkey, "Ctrl+Alt+J");
    assert_eq!(DesktopSettings::shortcut_defaults(true).len(), 4);
    assert_eq!(DesktopSettings::shortcut_defaults(false).len(), 10);
    assert_eq!(resolve_shortcut(&settings, "Ctrl+Alt+J"), None);
    assert_eq!(
        validate_shortcut(&settings, ShortcutCommand::NewNote, "Ctrl+Alt+M"),
        Ok(())
    );
}

#[test]
fn test_new_journal_binding_rejects_global_and_cross_scope_duplicates() {
    let settings = DesktopSettings::default();
    assert_eq!(
        validate_shortcut(&settings, ShortcutCommand::NewJournal, "Ctrl+Alt+N"),
        Err(ShortcutError::Conflict(ShortcutCommand::NewTask))
    );
    assert_eq!(
        validate_shortcut(&settings, ShortcutCommand::NewJournal, "Ctrl+4"),
        Err(ShortcutError::Conflict(ShortcutCommand::OpenJournal))
    );
    assert_eq!(
        validate_shortcut(&settings, ShortcutCommand::SaveCurrent, "Primary+Alt+J"),
        Err(ShortcutError::Conflict(ShortcutCommand::NewJournal))
    );
}

#[test]
fn test_global_combinations_require_a_system_modifier_and_canonical_order() {
    let settings = DesktopSettings::default();
    for value in [
        "Shift+A",
        "A",
        "Space",
        "Ctrl+Comma",
        "Primary+A",
        "Alt+Ctrl+A",
        "Ctrl+F01",
    ] {
        assert_eq!(
            validate_shortcut(&settings, ShortcutCommand::ShowApp, value),
            Err(ShortcutError::Format)
        );
    }
    for value in [
        "Ctrl+F12",
        "Alt+9",
        "Shift+Super+Space",
        "Ctrl+Alt+Shift+Super+Z",
    ] {
        assert!(validate_shortcut(&settings, ShortcutCommand::ShowApp, value).is_ok());
    }
}

#[test]
fn test_local_combinations_protect_standard_editing_and_fixed_keys() {
    let settings = DesktopSettings::default();
    for value in [
        "Primary+C",
        "Primary+X",
        "Primary+V",
        "Primary+A",
        "Primary+Z",
        "Primary+Y",
        "Primary+Shift+Z",
    ] {
        assert_eq!(
            validate_shortcut(&settings, ShortcutCommand::SaveCurrent, value),
            Err(ShortcutError::Reserved)
        );
        assert_eq!(
            validate_shortcut(
                &settings,
                ShortcutCommand::ShowApp,
                &value.replace("Primary", "Ctrl")
            ),
            Err(ShortcutError::Reserved)
        );
    }
    for value in [
        "Ctrl+K",
        "Alt+K",
        "Primary+Enter",
        "Primary+Delete",
        "Primary+Super+K",
    ] {
        assert_eq!(
            validate_shortcut(&settings, ShortcutCommand::SaveCurrent, value),
            Err(ShortcutError::Format)
        );
    }
    assert!(validate_shortcut(
        &settings,
        ShortcutCommand::SaveCurrent,
        "Primary+Alt+Shift+F12"
    )
    .is_ok());
}

#[test]
fn test_conflicts_expand_primary_across_scopes_and_never_overwrite() {
    let mut settings = DesktopSettings::default();
    let before = settings.clone();
    assert_eq!(
        validate_shortcut(&settings, ShortcutCommand::ShowApp, "Ctrl+1"),
        Err(ShortcutError::Conflict(ShortcutCommand::OpenToday))
    );
    assert_eq!(settings, before);
    settings.show_hotkey = "Ctrl+Alt+K".to_owned();
    assert_eq!(
        validate_shortcut(&settings, ShortcutCommand::SaveCurrent, "Primary+Alt+K"),
        Err(ShortcutError::Conflict(ShortcutCommand::ShowApp))
    );
}

#[test]
fn test_capture_and_labels_are_canonical_and_clear_has_no_stale_hint() {
    assert_eq!(
        capture_shortcut(ShortcutCommand::ShowApp, "F12", true, true, true, true).unwrap(),
        "Ctrl+Alt+Shift+Super+F12"
    );
    assert_eq!(
        capture_shortcut(
            ShortcutCommand::OpenSettings,
            "Comma",
            true,
            false,
            false,
            false
        )
        .unwrap(),
        "Primary+Comma"
    );
    assert!(capture_shortcut(ShortcutCommand::NewTask, "A", false, false, true, false).is_err());
    assert_eq!(shortcut_label("Primary+Shift+Slash"), "Ctrl + Shift + /");
    assert_eq!(shortcut_label(""), "");
}
