use fastnote_store::board::BoardSnapshot;

use super::super::runtime::Runtime;

impl Runtime {
    pub(in crate::desktop) fn release_board(&self) {
        if self.board_page_visible() || self.board.borrow().pending.is_some() {
            return;
        }
        let mut state = self.board.borrow_mut();
        state.snapshot = BoardSnapshot::default();
        state.visible_ids.clear();
        state.hovered.clear();
        state.last_command = None;
        drop(state);
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_board_rows(slint::ModelRc::default());
            w.set_board_summary_parts(slint::ModelRc::default());
            w.set_board_targets(slint::ModelRc::default());
            w.set_board_plans(slint::ModelRc::default());
            w.set_board_description("".into());
            w.set_board_form_description("".into());
        });
    }

    pub(in crate::desktop) fn board_page_visible(&self) -> bool {
        self.main_content_visible()
            && self.controller.borrow().shell_view().page_label == "计划板"
            && self
                .with_ui(|ui| ui.shell.component().get_current_page() == "计划板")
                .unwrap_or(false)
    }
}
