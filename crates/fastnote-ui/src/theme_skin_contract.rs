//! THEME-01 D-THEME-09：公共输入/选区/滚动皮肤接线检查。
//! 仅核对源码契约，不创建窗口或宣称 IME/滚动已由用户验收。

const SCROLL: &str = include_str!("../ui/components/scroll-view.slint");
const TEXT: &str = include_str!("../ui/components/text-field.slint");
const TASK_FIELD: &str = include_str!("../ui/tasks/task-field.slint");
const EDITOR: &str = include_str!("../ui/components/markdown-editor.slint");
const TREE_ROW: &str = include_str!("../ui/notes/tree-row.slint");

#[test]
fn test_scroll_skin_reuses_public_scrollview_and_draws_with_theme_tokens() {
    for expected in [
        "import { ScrollView as StdScrollView } from \"std-widgets.slint\";",
        "scroll := StdScrollView {",
        "vertical-scrollbar-policy: ScrollBarPolicy.always-off;",
        "horizontal-scrollbar-policy: ScrollBarPolicy.always-off;",
        "@children",
        "component ThemedScrollBar inherits Rectangle",
        "in-out property <length> content-y <=> scroll.content-y;",
        "out property <length> visible-width: scroll.visible-width;",
        "callback scrolled <=> scroll.scrolled;",
        "ScrollBarPolicy.as-needed",
        "scroll-event(event)",
        "pointer-event(event)",
        "ShellPalette.border",
        "ShellPalette.secondary",
    ] {
        assert!(SCROLL.contains(expected), "{expected}");
    }
    assert!(!SCROLL.contains('#'));
    assert!(!SCROLL.contains("FluentPalette"));
}

#[test]
fn test_text_skin_keeps_public_text_engine_and_theme_selection_colors() {
    for expected in [
        "input := TextInput {",
        "selection-background-color: ShellPalette.primary-container;",
        "selection-foreground-color: ShellPalette.on-primary-container;",
        "single-line: true;",
        "single-line: false;",
        "ContextMenuArea {",
        "TextWrap.word-wrap",
        "input.select-all();",
        "input.cut();",
        "input.copy();",
        "input.paste();",
        "cursor-position-changed(position)",
        "scroll := ScrollView {",
        "vertical-scrollbar-policy: ScrollBarPolicy.as-needed;",
        "public function focus-input()",
    ] {
        assert!(TEXT.contains(expected), "{expected}");
    }
    assert!(!TEXT.contains('#'));
    assert!(!TEXT.contains("FluentPalette"));
}

#[test]
fn test_existing_fields_use_the_project_skin_without_standard_overlays() {
    for source in [TASK_FIELD, EDITOR, TREE_ROW] {
        assert!(source.contains("text-field.slint"));
        assert!(!source.contains("native-underline-cover"));
    }
    assert!(TASK_FIELD.contains("single := LineEdit {"));
    assert!(TASK_FIELD.contains("multi := TextEdit {"));
    assert!(EDITOR.contains("editor := TextEdit {"));
    assert!(TREE_ROW.contains("name := LineEdit {"));
    assert!(TASK_FIELD.contains("border-color: ShellPalette.danger;"));
    assert!(
        TREE_ROW.contains("root.rename-error != \"\" ? ShellPalette.danger : ShellPalette.border")
    );
}
