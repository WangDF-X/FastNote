//! SET-03：快捷键展示及业务接线契约；不创建窗口或模拟用户键盘。

use fastnote_core::ShortcutCommand;

#[test]
fn test_local_shortcuts_omit_small_explanations_but_keep_binding_actions_and_errors() {
    let page = include_str!("../ui/settings/hotkeys.slint");
    let local = page.split_once("title: \"应用内快捷键\";").unwrap().1;
    assert!(!local.contains("description:"));
    assert!(local.contains("text: \"导航\""));
    assert!(local.contains("text: \"操作\""));
    assert!(local.contains("root.view.local-defaults.error"));
    let row = include_str!("../ui/settings/shortcut-row.slint");
    assert!(row.contains("if root.global && root.data.status != \"\": Text"));
    assert!(row.contains("root.data.binding == \"\" ? \"未设置\" : root.data.binding"));
    assert!(row.contains("label: \"编辑\"") && row.contains("label: \"清除\""));
    assert!(row.contains("if root.data.error != \"\": Text"));
    assert!(page.contains("新建日记四项"));
}

#[test]
fn test_hint_indices_stay_aligned_after_adding_the_fourth_global_command() {
    let main = include_str!("../ui/app-window.slint");
    for (property, command) in [
        ("new-shortcut", ShortcutCommand::NewCurrent),
        ("save-shortcut", ShortcutCommand::SaveCurrent),
        ("close-shortcut", ShortcutCommand::CloseMainWindow),
        ("toggle-shortcut", ShortcutCommand::ToggleEditPreview),
    ] {
        assert!(main.contains(&format!(
            "{property}: root.shortcut-hints[{}];",
            command.index()
        )));
    }
    assert!(main.contains(&format!(
        "shortcut-hint: root.shortcut-hints[index + {}];",
        ShortcutCommand::GLOBAL.len()
    )));
    assert!(main.contains(&format!(
        "shortcut-hint: root.shortcut-hints[{}];",
        ShortcutCommand::OpenSettings.index()
    )));
}

#[test]
fn test_global_journal_uses_the_protected_today_editor_and_generation_scoped_focus() {
    let global = include_str!("../../fastnote-app/src/desktop/settings/global.rs");
    assert!(global.contains("ShortcutCommand::NewNote => self.show_capture()"));
    assert!(global.contains("ShortcutCommand::NewJournal => self.new_journal_shortcut()"));
    let shortcut = include_str!("../../fastnote-app/src/desktop/journal/shortcut.rs");
    let start = shortcut
        .split_once("fn new_journal_shortcut(")
        .unwrap()
        .1
        .split_once("fn apply_requested_journal(")
        .unwrap()
        .0;
    assert!(start.contains("self.observe_task_clock().sample.local.date()"));
    assert!(
        start
            .find("self.dispatch_action(Route::Journal { date }.to_action());")
            .unwrap()
            < start.rfind("self.show_main();").unwrap()
    );
    assert!(shortcut.contains("session.pending_date == Some(date)"));
    assert!(shortcut.contains("self.open_journal(date)"));
    assert!(shortcut.contains("let target = self.ui_target();"));
    assert!(shortcut.contains("self.dialog_blocked() || self.transient_input_blocks_close()"));
    assert!(!shortcut.contains("journal_execute("));
    let actions = include_str!("../../fastnote-app/src/desktop/actions.rs");
    assert!(actions.contains("request.retain_navigation(action)"));
    let hidden = include_str!("../../fastnote-app/src/desktop/tasks/requests/loading.rs");
    let hidden = hidden.split_once("fn task_page_hidden(").unwrap().1;
    assert!(hidden.contains("self.journal_shortcut.set(Default::default());"));
}
