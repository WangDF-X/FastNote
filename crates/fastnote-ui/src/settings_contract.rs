//! SET-01–03：仅检查源码接线；不能代替真实窗口、焦点与鼠标键盘手工验收。

const MAIN: &str = include_str!("../ui/app-window.slint");

#[test]
fn test_settings_keep_five_fixed_groups_data_subnavigation_and_about_page() {
    let workspace = include_str!("../ui/settings/workspace.slint");
    for label in ["通用与外观", "快捷键", "任务偏好", "数据管理", "关于"] {
        assert!(workspace.contains(&format!("label: \"{label}\"")));
    }
    assert!(workspace.contains("width: 200px;"));
    for label in ["存储位置", "备份与恢复", "导入导出"] {
        assert!(workspace.contains(&format!("label: \"{label}\"")));
    }
    assert!(workspace.contains(
        "selected: root.section == page.key || (page.key == \"data\" && root.data-section);"
    ));
    assert!(MAIN.contains("section == \"data\" ? \"settings:section:data\""));
    assert!(MAIN.contains("AboutPage {"));
    let general = include_str!("../ui/components/general-settings.slint");
    assert!(general.contains("title: \"开机启动\""));
    assert!(general.contains("status: \"安装后可用\""));
    assert!(general.contains("checked: root.view.autostart.checked;"));
    assert!(general.contains("settings:autostart:\" + (value ? \"true\" : \"false\")"));
    assert!(general.contains("title: \"主题风格\""));
    assert!(general.contains("for option[index] in root.view.theme-options: ThemeCard {"));
    assert!(general.contains("settings:appearance:theme:\" + option.id"));
    assert!(!general.contains("七主题完整规格尚待最终确认"));
    assert!(!general.contains("title: \"主题风格\"; status: \"后续开放"));
}

#[test]
fn test_about_matches_brand_card_and_update_layout() {
    let about = include_str!("../ui/settings/about.slint");
    // 单页排版：品牌区之后是版本/更新、许可证、资源入口和页脚。
    assert!(!about.contains("SettingCard {"));
    assert!(!about.contains("SettingsHeading { title: \"关于\";"));
    assert!(about.contains("source: ShellPalette.brand-icon;"));
    assert!(about.contains("text: \"FastNote\";"));
    assert!(about.contains("text: \"Windows x64\";"));
    assert!(about.contains("text: \"Made with\";"));
    assert!(about.contains("text: \"♥\";"));
    assert!(about.contains("AuthorLink {"));
    assert!(about.contains("root.action(\"about:author\")"));
    // 更新区由视图结构和状态驱动，四种状态颜色均已接线。
    assert!(about.contains("in property <AboutUpdateView> update;"));
    assert!(about.contains("VersionPill {"));
    assert!(about.contains("StatusPill {"));
    assert!(about.contains("root.update.state == 1 ? ShellPalette.success"));
    assert!(about.contains("root.update.state == 2 ? ShellPalette.primary-text"));
    assert!(about.contains("root.update.state == 4 ? ShellPalette.warning"));
    assert!(about.contains("root.action(\"about:check\")"));
    assert!(about.contains("if root.update.banner-open"));
    assert!(about.contains("for note in root.update.notes"));
    assert!(about.contains("root.update.progress + \"%\""));
    assert!(about.contains("root.action(\"about:update-download\")"));
    assert!(about.contains("root.action(\"about:releases\")"));
    assert!(about.contains("root.action(\"about:copy-version\")"));
    // 许可证行仍显示真实许可证名称和程序内查看入口。
    let license_row = about.split_once("license-row :=").unwrap().1;
    assert!(license_row.contains("text: root.license;"));
    assert!(license_row.contains("label: \"查看许可证内容\";"));
    assert!(license_row.contains("root.action(\"about:license\")"));
    // 资源入口整行可点击，且保留帮助提示与日志入口。
    assert!(about.contains("title: \"官方网站\";"));
    assert!(about.contains("title: \"GitHub 仓库\";"));
    assert!(about.contains("title: \"打开日志文件夹\";"));
    assert!(about.contains("root.action(\"about:homepage\")"));
    assert!(about.contains("root.action(\"about:github\")"));
    assert!(about.contains("root.action(\"about:logs\")"));
    assert!(about.contains("HelpTip {"));
    // 作者行紧贴左侧，不能被布局拉伸成四段。
    let author_line = about
        .split_once("author-line := HorizontalLayout {")
        .unwrap()
        .1;
    assert!(author_line
        .split_once("author-link := AuthorLink")
        .unwrap()
        .0
        .contains("horizontal-stretch: 0;"));
    // 品牌区固定在滚动区域之外，只有中间卡片滚动。
    assert!(
        about.find("// 品牌区固定在页面顶部").unwrap()
            < about.find("scroll := ScrollView").unwrap()
    );
    // 页脚固定在页面底部，内容缩短时把滚动位置夹回可滚动范围。
    assert!(about.find("card-two :=").unwrap() < about.find("// 页脚固定在页面下边框").unwrap());
    assert!(about.contains("changed max-scroll =>"));
    assert!(about.contains("changed banner-open =>"));
    assert!(!about.contains("about:third-party") && !about.contains("第三方"));
    assert!(MAIN.contains("in property <AboutUpdateView> about-update;"));
    assert!(MAIN.contains("update: root.about-update;"));
}

#[test]
fn test_license_is_shown_in_an_in_app_read_only_dialog() {
    let about = include_str!("../ui/settings/about.slint");
    assert!(about.contains("label: \"查看许可证内容\";"));
    let app = include_str!("../../fastnote-app/src/desktop/about.rs");
    assert!(app.contains("read_license_text"));
    assert!(!app.contains("open_text_document"));
    assert!(app.contains("open_web_link"));
    assert!(app.contains("copy_path_text"));
    assert!(app.contains("about:license-copy"));
    assert!(app.contains("about:copy-version"));
    assert!(app.contains("https://wangdf-x.github.io/FastNote/"));
    assert!(app.contains("https://github.com/WangDF-X/FastNote"));
    assert!(app.contains("https://github.com/WangDF-X/FastNote/releases"));
    assert!(app.contains("https://github.com/WangDF-X"));
    let update = include_str!("../../fastnote-app/src/desktop/about_update.rs");
    assert!(update.contains("pub(super) struct DemoUpdate"));
    assert!(update.contains("Phase::Available"));
    assert!(update.contains("DEMO_VERSION"));
    assert!(update.contains("banner_open"));
    let dialog = include_str!("../ui/settings/license-dialog.slint");
    assert!(dialog.contains("export component LicenseDialog inherits Rectangle {"));
    assert!(dialog.contains("ScrollView {"));
    assert!(dialog.contains("text: root.text;"));
    assert!(dialog.contains("event.text == \"\\u{1b}\""));
    assert!(dialog.contains("label: \"关闭\";"));
    assert!(dialog.contains("label: \"复制全文\";"));
    assert!(dialog.contains("copy-requested"));
    assert!(MAIN.contains("import { LicenseDialog } from \"settings/license-dialog.slint\";"));
    assert!(MAIN.contains("open: root.about-license-open;"));
    assert!(MAIN.contains("closed => {"));
    assert!(MAIN.contains("root.route_action(\"about:license-close\")"));
    assert!(MAIN.contains("copy-requested => {"));
    assert!(MAIN.contains("root.route_action(\"about:license-copy\")"));
    assert!(MAIN.contains("root.about-license-open"));
}

#[test]
fn test_failed_settings_load_keeps_retry_and_back_without_enabling_writes() {
    let workspace = include_str!("../ui/settings/workspace.slint");
    assert!(workspace.contains("visible: root.state == 1; @children"));
    assert!(workspace.contains("if root.state == 0: PageSkeleton"));
    assert!(workspace.contains("if root.state == 2: ErrorState"));
    assert!(workspace.contains("retry-focus-key: \"settings-retry\""));
    assert!(MAIN.contains("root.desktop-state == 0 ? \"settings-back\""));
    assert!(MAIN.contains("enabled: root.desktop-state == 1 && !root.desktop-busy && !root.dialog-visible && !root.shortcut-dialog-open;"));
    assert!(MAIN.contains("back-enabled: !root.dialog-visible && !root.shortcut-dialog-open;"));
    let card = include_str!("../ui/settings/card.slint");
    assert!(card.contains("if root.error != \"\": Text { text: root.error; wrap: word-wrap;"));
}

#[test]
fn test_ball_sliders_separate_live_draft_from_pointer_release_and_keyboard_commit() {
    let slider = include_str!("../ui/settings/slider.slint");
    let moved = slider
        .split_once("moved =>")
        .unwrap()
        .1
        .split_once('\n')
        .unwrap()
        .0;
    assert!(moved.contains("root.from-pointer(self.mouse-x)"));
    assert!(!moved.contains("committed("));
    assert!(slider.contains("PointerEventKind.up) { root.from-pointer(self.mouse-x); root.committed(root.draft-value); }"));
    assert!(slider
        .contains("PointerEventKind.cancel) { root.draft-value = root.normalized(root.value); }"));
    for key in [
        "LeftArrow",
        "RightArrow",
        "UpArrow",
        "DownArrow",
        "Home",
        "End",
    ] {
        assert!(slider.contains(&format!("Key.{key}")));
    }
    assert!(slider.contains("root.committed(root.draft-value);"));
    assert!(!slider.contains("LineEdit"));
    let general = include_str!("../ui/components/general-settings.slint");
    assert!(general.contains("minimum: 48; maximum: 96; step: 4;"));
    assert!(general.contains("minimum: 30; maximum: 100; step: 5;"));
    assert!(general.contains("size-slider.draft-value * 1px"));
    assert!(general.contains("opacity: opacity-slider.draft-value / 100;"));
}

#[test]
fn test_ball_restore_clears_old_hover_and_grab_before_arming_a_fresh_idle_deadline() {
    // 只验证生命周期接线，不创建窗口或模拟桌面输入；实际 3 秒效果由用户验收。
    let idle = include_str!("../../fastnote-app/src/desktop/ball/idle.rs");
    let reset = idle
        .split_once("fn reset_ball_interaction(")
        .unwrap()
        .1
        .split_once("fn start_ball_idle(")
        .unwrap()
        .0;
    assert!(reset.contains("self.ball_interacted();"));
    assert!(
        reset.contains("dispatch_event_with_result(slint::platform::WindowEvent::PointerExited)")
    );
    assert!(idle.contains("TimerMode::SingleShot, Duration::from_secs(3)"));
    let ball = include_str!("../../fastnote-app/src/desktop/ball.rs");
    let show = ball
        .split_once("fn show_ball_window(")
        .unwrap()
        .1
        .split_once("fn configure_ball_native(")
        .unwrap()
        .0;
    assert!(
        show.find("self.reset_ball_interaction();").unwrap()
            < show.find("self.ball.show()").unwrap()
    );
    assert!(show.find("self.ball.show()").unwrap() < show.find("self.start_ball_idle();").unwrap());
    let presentation = include_str!("../../fastnote-app/src/desktop/presentation/mod.rs");
    let hide = presentation
        .split_once("impl Surfaces for Runtime {")
        .unwrap()
        .1
        .split_once("fn show(")
        .unwrap()
        .0;
    assert!(
        hide.find("self.hide_ball_window()?;").unwrap()
            < hide.find("self.reset_ball_interaction();").unwrap()
    );
}

#[test]
fn test_hidden_ball_input_cleanup_cannot_rearm_the_idle_timer_or_finish_an_old_drag() {
    let idle = include_str!("../../fastnote-app/src/desktop/ball/idle.rs");
    let timer = idle.split_once("fn start_ball_idle(").unwrap().1;
    assert!(timer.contains("if self.ball_fading_out.get() || !self.ball.window().is_visible() {"));
    assert!(
        timer.find("self.ball_idle_timer.stop();").unwrap() < timer.find("let target =").unwrap()
    );
    let hover = idle.split_once("fn ball_hover_changed(").unwrap().1;
    assert!(hover.contains(
        "if !hovered && !self.ball_fading_out.get() && self.ball.window().is_visible() {"
    ));
    let ball = include_str!("../../fastnote-app/src/desktop/ball.rs");
    let pointer = ball
        .split_once("fn ball_pointer(")
        .unwrap()
        .1
        .split_once("fn move_ball(")
        .unwrap()
        .0;
    assert!(
        pointer.find("|| !self.ball.window().is_visible()").unwrap()
            < pointer.find("cursor_position()").unwrap()
    );
    assert!(
        pointer.find("|| !self.ball.window().is_visible()").unwrap()
            < pointer.find("self.move_ball(pointer);").unwrap()
    );
}

#[test]
fn test_sidebar_hover_cannot_open_a_popup_over_the_next_click_target() {
    let control = include_str!("../ui/components/shell-control.slint");
    assert!(!control.contains("PopupWindow"));
    assert!(!control.contains("hint.show()") && !control.contains("hint.close()"));
    let mouse = control.split_once("mouse-area := TouchArea {").unwrap().1;
    assert!(mouse.contains("x: 0px; y: 0px; width: parent.width; height: parent.height;"));
    assert!(mouse.contains("keyboard.focus();") && mouse.contains("root.activated();"));
    assert!(control.contains("mouse-area.has-hover ? ShellPalette.hover"));
    assert!(control.contains("accessible-label:") && control.contains("root.shortcut-hint"));
}

#[test]
fn test_ball_slider_labels_rail_bounds_and_hit_area_have_separate_explicit_geometry() {
    let slider = include_str!("../ui/settings/slider.slint");
    let block = |name: &str| {
        slider
            .split_once(&format!("{name} :="))
            .unwrap()
            .1
            .split_once('}')
            .unwrap()
            .0
    };
    for label in ["label-text", "value-text"] {
        assert!(block(label).contains("y: 0px;"));
        assert!(block(label).contains("height: 22px;"));
    }
    for label in ["minimum-text", "maximum-text"] {
        assert!(block(label).contains("y: 60px;"));
        assert!(block(label).contains("height: 18px;"));
    }
    assert!(block("slider-touch").contains("x: 0px; y: 24px; width: parent.width; height: 32px;"));
    assert!(block("track").contains("x: 8px; y: 38px;"));
    assert!(block("filled").contains("x: 0px; y: 0px; width: root.ratio * parent.width;"));
    assert!(block("thumb").contains("x: root.ratio * parent.width - self.width / 2;"));
    assert!(slider.contains("clamp((x - track.x) / track.width, 0, 1)"));
    for bound in ["preferred-height", "min-height", "max-height"] {
        assert!(slider.contains(&format!("{bound}: 80px;")));
    }
    let pixels = |name: &str, property: &str| -> u32 {
        block(name)
            .split_once(&format!("{property}:"))
            .unwrap()
            .1
            .split_once("px")
            .unwrap()
            .0
            .trim()
            .parse()
            .unwrap()
    };
    assert!(
        pixels("label-text", "y") + pixels("label-text", "height") <= pixels("slider-touch", "y")
    );
    assert!(
        pixels("slider-touch", "y") + pixels("slider-touch", "height")
            <= pixels("minimum-text", "y")
    );
    assert!(pixels("minimum-text", "y") + pixels("minimum-text", "height") <= 80);
    assert_eq!(
        pixels("track", "y") + pixels("track", "height") / 2,
        pixels("slider-touch", "y") + pixels("slider-touch", "height") / 2
    );
}

#[test]
fn test_shortcut_editor_traps_real_focus_and_captures_drafts_without_immediate_save() {
    let dialog = include_str!("../ui/settings/shortcut-dialog.slint");
    assert!(dialog.contains("if (cancel.focused)"));
    assert!(dialog.contains("else if (confirm.focused)"));
    assert!(!dialog.contains("focus-index"));
    assert!(dialog.contains("if (ShellFocus.ime-composing) { return reject; }"));
    assert!(dialog.contains("root.captured(event.text,"));
    assert!(dialog.contains("root.valid) { root.confirmed();"));
    assert!(dialog.contains("enabled: root.valid;"));
    assert!(!dialog.contains("root.action("));
    let keyboard = include_str!("../../fastnote-app/src/desktop/settings/keyboard.rs");
    let capture = keyboard
        .split_once("fn capture_shortcut(")
        .unwrap()
        .1
        .split_once("fn apply_captured_shortcut(")
        .unwrap()
        .0;
    assert!(!capture.contains("queue_setting("));
    assert!(keyboard.contains("fn capture_registered_shortcut("));
    assert!(keyboard.contains("self.apply_captured_shortcut(result);"));
    let projection = include_str!("../../fastnote-app/src/desktop/settings/projection.rs");
    assert!(projection.contains("let global_count = ShortcutCommand::GLOBAL.len();"));
    assert!(projection
        .contains("let navigation_end = global_count + ShortcutCommand::NAVIGATION.len();"));
    assert!(projection.contains("rows[..global_count].to_vec()"));
    assert!(projection.contains("rows[global_count..navigation_end].to_vec()"));
    assert!(projection.contains("rows[navigation_end..].to_vec()"));
    assert!(MAIN.contains(
        "root.dialog-visible || root.shortcut-dialog-open || root.about-license-open || root.ime-composing"
    ));
}

#[test]
fn test_shortcut_hints_use_confirmed_bindings_and_clear_removes_outdated_teaching() {
    let projection = include_str!("../../fastnote-app/src/desktop/settings/projection.rs");
    assert!(projection.contains("shortcut_label(confirmed.binding(command))"));
    let notes = include_str!("../ui/notes/page.slint");
    let journal = include_str!("../ui/journal/page.slint");
    assert!(!notes.contains("Ctrl+/"));
    assert!(!journal.contains("Ctrl+S") && !journal.contains("Ctrl+/"));
    assert!(journal.contains("root.save-shortcut == \"\" ? \"\""));
    assert!(journal.contains("root.toggle-shortcut == \"\" ? \"\""));
    assert!(MAIN.contains("save-shortcut: root.shortcut-hints[11];"));
    assert!(MAIN.contains("close-shortcut: root.shortcut-hints[12];"));
    assert!(MAIN.contains("root.resolve-shortcut(event.text,"));
}

#[test]
fn test_capture_is_independent_and_native_events_are_deferred_without_main_construction() {
    let connect = include_str!("../../fastnote-app/src/desktop/capture/connect.rs");
    assert!(connect.contains("QuickCaptureWindow::new()"));
    assert!(connect.contains("WindowEvent::ThemeChanged(_) | WindowEvent::Focused(true)"));
    assert!(connect.contains("Timer::single_shot(Duration::ZERO"));
    for factory in [
        "MainWindow::new",
        "UiSession::new",
        "ensure_ui(",
        "load_notes(",
    ] {
        assert!(!connect.contains(factory), "capture: {factory}");
    }
    let global = include_str!("../../fastnote-app/src/desktop/settings/global.rs");
    assert!(global.contains("ShortcutCommand::NewNote => self.show_capture()"));
    let window = include_str!("../ui/notes/quick-capture.slint");
    assert!(window.contains("always-on-top: true;"));
    assert!(window.contains("min-width: 360px; min-height: 240px;"));
    assert!(window.contains("if root.confirm-close: CaptureCloseDialog"));
    assert!(window.contains("if !root.saved: ActionButton"));
    let actions = include_str!("../../fastnote-app/src/desktop/capture/actions.rs");
    let save = actions.split_once("fn save_capture(").unwrap().1;
    assert!(save.find("capture.saved").unwrap() < save.find("NoteCommand::Create").unwrap());
    assert!(
        save.find("self.close_capture();").unwrap() < save.find("NoteCommand::Create").unwrap()
    );
    let close = include_str!("../../fastnote-app/src/desktop/close.rs");
    let close = close.split_once("let plan = close_plan(").unwrap().1;
    assert!(
        close
            .find("self.defer_capture_exit(explicit_exit)")
            .unwrap()
            < close.find("self.finish_exit();").unwrap()
    );
}

#[test]
fn test_calendar_and_board_new_forms_keep_escape_submit_and_tab_inside_the_form() {
    let calendar = include_str!("../ui/calendar/create-dialog.slint");
    assert_eq!(
        calendar.matches("escaped => { root.cancelled(); }").count(),
        2
    );
    assert!(calendar.contains("if (title-field.focused)"));
    assert!(calendar.contains("else if (cancel.focused)"));
    let board = include_str!("../ui/board/page.slint");
    assert!(board.contains("function form-tab(backward: bool)"));
    assert!(board.contains("root.form-tab(event.modifiers.shift"));
    assert!(board.contains("escaped => { root.form-open = false; }"));
    assert!(board.contains("submit-on-primary-enter: true; submitted => { root.submit-form(); }"));
    for source in [calendar, board] {
        assert!(source.contains("ShellFocus.ime-composing || root.busy"));
        assert!(source.contains("event.modifiers.control && !event.modifiers.alt && !event.modifiers.meta && !event.modifiers.shift && event.text == Key.Return"));
        assert!(source.contains("event.text == Key.Tab || event.text == \"\\u{19}\""));
    }
}

#[test]
fn test_density_changes_keep_page_models_and_restore_only_the_same_route_and_generation() {
    for source in [
        include_str!("../ui/tasks/today-page.slint"),
        include_str!("../ui/calendar/page.slint"),
        include_str!("../ui/notes/page.slint"),
        include_str!("../ui/journal/page.slint"),
        include_str!("../ui/board/page.slint"),
    ] {
        assert!(source.contains("ShellDensity.page-inset"));
    }
    let board = include_str!("../ui/board/page.slint");
    assert!(board.contains("root.rows.length * ShellDensity.board-row-pitch"));
    assert!(board.contains("floor(handle.mouse-y / ShellDensity.board-row-pitch)"));
    let density = include_str!("../../fastnote-app/src/desktop/settings/density.rs");
    assert!(density.contains("get_density_scroll_token() == token"));
    assert!(density.contains("get_route_debug() != self.route"));
    assert!(!density.contains("set_note_content(") && !density.contains("set_journal_content("));
    let navigation = include_str!("../../fastnote-app/src/desktop/settings/navigation.rs");
    assert!(navigation.contains("get_settings_scroll_token() == token"));
    assert!(navigation.contains("get_settings_section().as_str() == section.value()"));
}
