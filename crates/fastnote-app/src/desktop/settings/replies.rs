use std::rc::Rc;

use fastnote_core::DesktopSetting;
use fastnote_store::StoreError;
use fastnote_ui::{storage_message, ToastKind};
use slint::ComponentHandle;

use super::{PreparedSetting, SettingRequest, WritePhase};
use crate::desktop::runtime::Runtime;

impl Runtime {
    pub(in crate::desktop) fn setting_saved(
        self: &Rc<Self>,
        id: u64,
        result: Result<(), StoreError>,
    ) {
        let Some(mut request) = self.settings_session.borrow_mut().requests.remove(&id) else {
            return;
        };
        if request.phase == WritePhase::Compensating {
            let message = match result {
                Ok(()) => {
                    self.clear_setting_repairs(&request.previous);
                    request
                        .failure
                        .take()
                        .unwrap_or_else(|| "设置未修改，请重试。".to_owned())
                }
                Err(error) => {
                    self.mark_setting_repair(&request.previous);
                    format!(
                        "设置恢复未能持久化，系统状态与配置可能不一致，请重试。\n日志 ID：{}",
                        error.log_id()
                    )
                }
            };
            self.finish_setting_failure(id, request, message);
        } else if let Err(error) = result {
            let restored = self.rollback_setting(&mut request);
            let message = if restored {
                format!(
                    "{}\n日志 ID：{}",
                    storage_message(error.code()),
                    error.log_id()
                )
            } else {
                format!(
                    "{}\n系统状态未能完全恢复，请重试。\n日志 ID：{}",
                    storage_message(error.code()),
                    error.log_id()
                )
            };
            self.finish_setting_failure(id, request, message);
        } else {
            let finalized = match request.prepared.as_mut() {
                Some(PreparedSetting::Hotkeys(prepared)) => {
                    self.hotkeys.borrow_mut().commit(prepared).is_ok()
                }
                _ => true,
            };
            if !finalized {
                let restored = self.rollback_setting(&mut request);
                request.prepared = None;
                request.phase = WritePhase::Compensating;
                request.failure = Some(
                    if restored {
                        "系统未能替换旧组合，已恢复原绑定，请重试。"
                    } else {
                        "系统未能完全恢复原绑定，请重试。"
                    }
                    .to_owned(),
                );
                if self
                    .worker
                    .save_setting(id, request.previous.clone(), false)
                    .is_ok()
                {
                    self.settings_session
                        .borrow_mut()
                        .requests
                        .insert(id, request);
                } else {
                    self.mark_setting_repair(&request.previous);
                    self.finish_setting_failure(
                        id,
                        request,
                        "原绑定恢复未能持久化，请重试或重新启动。".to_owned(),
                    );
                }
            } else {
                let relevant = self
                    .settings_session
                    .borrow()
                    .flow
                    .relevant(id, request.error_key);
                let apply = self.settings_session.borrow_mut().flow.commit(id);
                self.settings_session
                    .borrow_mut()
                    .flow
                    .clear_request_error(id, request.error_key);
                let changes: Vec<_> = request
                    .changes
                    .iter()
                    .filter(|change| apply.contains(&change.key()))
                    .cloned()
                    .collect();
                for change in &changes {
                    self.settings.borrow_mut().apply(change);
                }
                self.clear_setting_repairs(&changes);
                if changes.iter().any(|change| {
                    change.key().starts_with("today.") || change.key() == "tasks.default_sort"
                }) {
                    for change in &changes {
                        if let DesktopSetting::TodayLaterCollapsed(value) = change {
                            self.tasks.borrow_mut().request_later_default(*value);
                        }
                    }
                    if request.reveal_unscheduled {
                        self.tasks.borrow_mut().request_unscheduled_reveal();
                    }
                    self.today_dirty.set(true);
                    self.request_today();
                }
                if changes
                    .iter()
                    .any(|change| matches!(change, DesktopSetting::WeekStart(_)))
                {
                    self.release_calendar();
                    self.load_calendar();
                }
                self.sync_settings();
                if relevant {
                    self.restore_setting_focus(&request);
                }
            }
        }
        self.start_setting_requests();
        self.sync_settings();
    }

    pub(in crate::desktop) fn setting_superseded(self: &Rc<Self>, id: u64) {
        self.settings_session.borrow_mut().requests.remove(&id);
        self.settings_session.borrow_mut().flow.superseded(id);
        self.start_setting_requests();
        self.sync_settings();
    }

    pub(super) fn finish_setting_failure(&self, id: u64, request: SettingRequest, message: String) {
        let relevant =
            self.settings_session
                .borrow_mut()
                .flow
                .fail(id, request.error_key, message.clone());
        if relevant {
            self.notice(ToastKind::Error, message);
            self.restore_setting_focus(&request);
        }
        self.sync_settings();
    }

    fn restore_setting_focus(&self, request: &SettingRequest) {
        if !self.main_content_visible() || self.dialog_blocked() {
            return;
        }
        if let Some((generation, section, anchor)) = &request.origin {
            if self.ui_epoch.get().session() != Some(*generation) {
                return;
            }
            let _ = self.with_ui(|ui| {
                let window = ui.shell.component();
                if window.get_current_page() == "设置"
                    && window.get_settings_section().as_str() == section
                    && window
                        .global::<fastnote_ui::ShellFocus>()
                        .get_anchor()
                        .as_str()
                        == anchor
                    && !request
                        .changes
                        .iter()
                        .any(|change| self.settings_session.borrow().flow.busy(change.key()))
                {
                    window
                        .global::<fastnote_ui::ShellFocus>()
                        .set_anchor(anchor.clone().into());
                    window.invoke_restore_task_focus();
                }
            });
        }
    }
}
