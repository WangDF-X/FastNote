use super::*;

impl Runtime {
    pub(in crate::desktop::board) fn connect_move_dialog(self: &Rc<Self>, window: &MainWindow) {
        window.on_today_move({
            let weak = self.ui_target();
            move |id| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.open_today_move(id.as_str());
                }
            }
        });
        window.on_task_plan_move({
            let weak = self.ui_target();
            move || {
                let Some(runtime) = weak.upgrade() else {
                    return;
                };
                let source = runtime.tasks.borrow().editor.as_ref().map(|e| {
                    (
                        e.detail.task.id,
                        e.detail.task.title.clone(),
                        e.detail.context.child_total > 0,
                        e.detail.context.read_only,
                        e.dirty() || e.in_flight.is_some(),
                    )
                });
                if let Some((id, title, children, read_only, dirty)) = source {
                    if dirty {
                        runtime.notice(ToastKind::Info, "请等待任务保存完成后再调整所属计划");
                    } else if !read_only {
                        runtime.open_move(id, title, children);
                    }
                }
            }
        });
        window.on_move_plan_chosen({
            let weak = self.ui_target();
            move |index| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.choose_move_plan(index);
                }
            }
        });
        window.on_move_stage_chosen({
            let weak = self.ui_target();
            move |index| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.choose_move_stage(index);
                }
            }
        });
        window.on_move_parent_chosen({
            let weak = self.ui_target();
            move |index| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.choose_move_parent(index);
                }
            }
        });
        window.on_move_confirmed({
            let weak = self.ui_target();
            move || {
                if let Some(runtime) = weak.upgrade() {
                    runtime.submit_move(false);
                }
            }
        });
        window.on_move_detach_confirmed({
            let weak = self.ui_target();
            move || {
                if let Some(runtime) = weak.upgrade() {
                    runtime.submit_move(true);
                }
            }
        });
        window.on_move_cancelled({
            let weak = self.ui_target();
            move || {
                if let Some(runtime) = weak.upgrade() {
                    runtime.close_move();
                }
            }
        });
    }
}
