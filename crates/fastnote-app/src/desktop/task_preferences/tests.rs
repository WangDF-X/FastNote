use super::*;

#[test]
fn test_hidden_creation_notice_has_an_explicit_persistent_reveal_action_without_changing_preferences(
) {
    assert_eq!(hidden_task_created(TodayPreferences::default()), None);
    let preferences = TodayPreferences {
        show_unscheduled: false,
        ..Default::default()
    };
    let request = hidden_task_created(preferences).unwrap();
    assert_eq!(request.kind, ToastKind::Info);
    assert_eq!(request.message, "任务已添加，待安排分组已隐藏。");
    assert_eq!(request.kind.duration_ms(request.action.is_some()), 6000);
    let action = request.action.unwrap();
    assert_eq!(action.label, "撤销隐藏分组");
    assert_eq!(action.command, REVEAL_ACTION);
    assert!(!preferences.show_unscheduled);
}

#[test]
fn test_preference_save_failure_returns_before_applying_snapshot_and_success_requeries_today() {
    // 仅检查接线，真实事务由 store/worker 测试验证；不创建窗口。
    let source = include_str!("../settings/replies.rs");
    let (failed, success) = source.split_once("let apply =").unwrap();
    assert!(failed.contains("self.finish_setting_failure(id, request, message)"));
    assert!(!failed.contains("self.settings.borrow_mut().apply(change)"));
    assert!(success.contains("self.settings.borrow_mut().apply(change)"));
    assert!(success.contains("self.request_today();"));
    assert!(success.contains("request_unscheduled_reveal();"));
    let replies = include_str!("../tasks/replies.rs");
    assert!(replies.contains("if preferences.show_unscheduled {"));
    assert!(replies.contains("self.emit_ui(UiEffect::Toast(request))"));
    assert!(include_str!("../tasks/replies/today.rs").contains("take_unscheduled_reveal()"));
}

#[test]
fn test_modal_disabling_is_live_in_the_ui_and_does_not_stick_in_the_preference_snapshot() {
    let projection = include_str!("../settings/projection.rs");
    assert!(!projection.contains("self.can_task_interact()"));
    assert!(!projection.contains("get_dialog_visible()"));
    assert!(projection.contains("session.flow.busy(sample.key())"));
    let main = include_str!("../../../../fastnote-ui/ui/app-window.slint");
    assert!(main.contains("enabled: root.desktop-state == 1 && !root.desktop-busy && !root.dialog-visible && !root.shortcut-dialog-open;"));
}

#[test]
fn test_preference_focus_is_limited_to_current_preference_controls() {
    let source = include_str!("../settings/replies.rs")
        .split_once("fn restore_setting_focus(")
        .unwrap()
        .1;
    assert!(source.contains("!self.main_content_visible()"));
    assert!(source.contains("self.dialog_blocked()"));
    assert!(source.contains("window.get_current_page() == \"设置\""));
}
