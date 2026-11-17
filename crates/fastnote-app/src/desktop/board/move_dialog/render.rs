use super::*;

impl Runtime {
    pub(super) fn paint_move(&self) {
        let state = self.board.borrow();
        let m = &state.move_dialog;
        let stages = m.stages();
        let parents = m.parents();
        let plan_name = m
            .plan
            .checked_sub(1)
            .and_then(|i| m.plans.get(i))
            .map(|p| p.1.as_str())
            .unwrap_or("独立任务");
        let stage_name = m
            .stage
            .checked_sub(1)
            .and_then(|i| stages.get(i))
            .map(|t| t.title.as_str());
        let parent_name = m
            .parent
            .checked_sub(1)
            .and_then(|i| parents.get(i))
            .map(|t| t.title.as_str());
        let preview = [Some(plan_name), stage_name, parent_name]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_move_task_title(m.title.clone().into());
            w.set_move_plan_labels(labels(
                std::iter::once("不属于计划".to_string())
                    .chain(m.plans.iter().map(|p| p.1.clone())),
            ));
            w.set_move_stage_labels(labels(
                std::iter::once("不属于阶段".to_string())
                    .chain(stages.iter().map(|t| t.title.clone())),
            ));
            w.set_move_parent_labels(labels(
                std::iter::once("不作为子任务".to_string())
                    .chain(parents.iter().map(|t| t.title.clone())),
            ));
            w.set_move_plan_index(m.plan as i32);
            w.set_move_stage_index(m.stage as i32);
            w.set_move_parent_index(m.parent as i32);
            w.set_move_plan_hint("留空表示独立任务。".into());
            w.set_move_stage_hint(
                if m.plan == 0 {
                    "请先选择计划。"
                } else {
                    "留空表示计划根任务。"
                }
                .into(),
            );
            w.set_move_parent_hint(
                if m.has_children {
                    "该任务已有子任务，不能移为子任务。"
                } else {
                    "留空表示不作为子任务。"
                }
                .into(),
            );
            w.set_move_stage_enabled(m.loaded && m.plan != 0);
            w.set_move_parent_enabled(m.loaded && !m.has_children);
            w.set_move_preview(preview.into());
        });
    }
}
