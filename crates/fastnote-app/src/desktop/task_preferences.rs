use fastnote_core::TodayPreferences;
use fastnote_ui::{ToastAction, ToastKind, ToastRequest};

const REVEAL_ACTION: &str = "settings:tasks:reveal-unscheduled";

/// Q-SET-10：仅成功创建且未安排组被隐藏时提示；快捷恢复不包含任务正文。
pub(super) fn hidden_task_created(preferences: TodayPreferences) -> Option<ToastRequest> {
    (!preferences.show_unscheduled).then(|| ToastRequest {
        kind: ToastKind::Info,
        message: "任务已添加，待安排分组已隐藏。".to_owned(),
        action: Some(ToastAction {
            label: "撤销隐藏分组".to_owned(),
            command: REVEAL_ACTION.to_owned(),
        }),
    })
}

#[cfg(test)]
mod tests;
