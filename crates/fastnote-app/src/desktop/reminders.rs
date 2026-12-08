//! REM-01 §5.2：运行期提醒调度、平台投递与结果落库。
//!
//! 计时器只触发内部 DB 命令；平台调用不在数据库事务内，失败记 failed。

use std::rc::Rc;
use std::time::Duration;

use fastnote_core::{
    DeliveryOutcome, DispatchResult, NotificationErrorCode, NotificationKind, NotificationOutcome,
    NotificationPort, NotificationRequest, NotificationState, NotificationStatus, Query,
    QueryResult, ReminderFeedEntry, ReminderOwner, TaskClock,
};
use fastnote_store::TaskStoreError;
use fastnote_ui::{ReminderFeedRow, ToastAction, ToastKind, ToastRequest};
use slint::TimerMode;

use crate::clock::SystemClock;
use crate::desktop::effects::UiEffect;
use crate::desktop::runtime::Runtime;

/// 不读取全表轮询：最近游标 + 最多 30 秒的时钟/唤醒兜底。
const MAX_CHECK: Duration = Duration::from_secs(30);

impl Runtime {
    /// 内核装配完成后启动；无主窗也继续调度。
    pub(super) fn start_reminder_scheduler(self: &Rc<Self>) {
        self.reminder_paused.set(false);
        self.schedule_reminder_wakeup();
    }

    /// 恢复/导入期间暂停领取与投递；成功替换后由重启后的新进程重新调度。
    pub(super) fn pause_reminder_dispatcher(&self) {
        self.reminder_paused.set(true);
        self.reminder_timer.stop();
        self.reminder_dispatch_pending.set(false);
        self.reminder_validate_pending.set(false);
        self.reminder_pending_dispatch.borrow_mut().take();
    }

    pub(super) fn resume_reminder_dispatcher(self: &Rc<Self>) {
        if self.finished.get() || self.closing.get() {
            return;
        }
        self.reminder_paused.set(false);
        self.schedule_reminder_wakeup();
    }

    /// 查询最近游标并重新设置单次计时器。
    pub(super) fn schedule_reminder_wakeup(self: &Rc<Self>) {
        if self.finished.get() || self.closing.get() || self.reminder_paused.get() {
            return;
        }
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        if self.worker.reminder_next_due(id).is_err() {
            self.arm_reminder_timer(MAX_CHECK);
        }
    }

    fn arm_reminder_timer(self: &Rc<Self>, delay: Duration) {
        if self.reminder_paused.get() || self.finished.get() || self.closing.get() {
            return;
        }
        let weak = Rc::downgrade(self);
        let delay = delay.max(Duration::from_millis(50));
        self.reminder_timer
            .start(TimerMode::SingleShot, delay, move || {
                if let Some(runtime) = weak.upgrade() {
                    runtime.request_reminder_dispatch();
                }
            });
    }

    /// 时钟/时区变化：先修正未来游标，再重新设置计时器。
    pub(super) fn resync_reminders(self: &Rc<Self>) {
        if self.finished.get() || self.closing.get() {
            return;
        }
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        if let Err(error) = self.worker.resync_reminders(id, SystemClock.now()) {
            tracing::warn!(error_kind = ?error, "reminder resync queue unavailable");
        }
    }

    fn request_reminder_dispatch(self: &Rc<Self>) {
        if self.finished.get()
            || self.closing.get()
            || self.reminder_paused.get()
            || self.reminder_dispatch_pending.get()
            || self.reminder_validate_pending.get()
        {
            return;
        }
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        if self
            .worker
            .dispatch_reminders(id, SystemClock.now())
            .is_err()
        {
            self.arm_reminder_timer(MAX_CHECK);
            return;
        }
        self.reminder_dispatch_pending.set(true);
    }

    pub(super) fn reminder_next_due_reply(
        self: &Rc<Self>,
        result: Result<Option<fastnote_core::DateTime<fastnote_core::Utc>>, TaskStoreError>,
    ) {
        let delay = match result {
            Ok(Some(at)) => {
                let remaining = at - SystemClock.now();
                remaining.to_std().unwrap_or(Duration::ZERO)
            }
            Ok(None) => MAX_CHECK,
            Err(error) => {
                crate::reminders::diagnose(None, "reminder_next_due", &error);
                MAX_CHECK
            }
        }
        .min(MAX_CHECK);
        self.arm_reminder_timer(delay);
    }

    pub(super) fn reminder_dispatched(
        self: &Rc<Self>,
        result: Result<DispatchResult, TaskStoreError>,
    ) {
        self.reminder_dispatch_pending.set(false);
        if self.finished.get() || self.closing.get() {
            return;
        }
        if self.reminder_paused.get() {
            if let Ok(dispatch) = result {
                let now = SystemClock.now();
                for intent in dispatch.intents {
                    self.settle(intent.delivery_id, DeliveryOutcome::Failed, now);
                }
            }
            return;
        }
        match result {
            Ok(dispatch) if !dispatch.intents.is_empty() => {
                let id = self.next_id.get();
                self.next_id.set(id.saturating_add(1));
                let intents = dispatch.intents.clone();
                *self.reminder_pending_dispatch.borrow_mut() = Some(dispatch);
                if self.worker.validate_reminders(id, intents).is_err() {
                    self.reminder_validate_failed();
                } else {
                    self.reminder_validate_pending.set(true);
                }
            }
            Ok(dispatch) => {
                self.deliver_reminders(dispatch);
                self.schedule_reminder_wakeup();
            }
            Err(error) => {
                crate::reminders::diagnose(None, "reminder_dispatch", &error);
                self.schedule_reminder_wakeup();
            }
        }
    }

    /// 投递前复核结果：失效候选记 suppressed，其余继续提交平台通知。
    pub(super) fn reminder_validated(
        self: &Rc<Self>,
        result: Result<fastnote_core::ReminderRecheck, TaskStoreError>,
    ) {
        self.reminder_validate_pending.set(false);
        if self.finished.get() || self.closing.get() {
            return;
        }
        if self.reminder_paused.get() {
            let Some(mut dispatch) = self.reminder_pending_dispatch.borrow_mut().take() else {
                return;
            };
            let now = SystemClock.now();
            for intent in dispatch.intents.drain(..) {
                self.settle(intent.delivery_id, DeliveryOutcome::Failed, now);
            }
            return;
        }
        let Some(mut dispatch) = self.reminder_pending_dispatch.borrow_mut().take() else {
            self.schedule_reminder_wakeup();
            return;
        };
        let now = SystemClock.now();
        match result {
            Ok(recheck) => {
                for delivery_id in recheck.suppressed {
                    self.settle(delivery_id, DeliveryOutcome::Suppressed, now);
                }
                dispatch.intents = recheck.valid;
            }
            Err(error) => {
                crate::reminders::diagnose(None, "reminder_recheck", &error);
                for intent in dispatch.intents.drain(..) {
                    self.settle(intent.delivery_id, DeliveryOutcome::Failed, now);
                }
            }
        }
        self.deliver_reminders(dispatch);
        self.schedule_reminder_wakeup();
    }

    fn reminder_validate_failed(self: &Rc<Self>) {
        self.reminder_validate_pending.set(false);
        let Some(mut dispatch) = self.reminder_pending_dispatch.borrow_mut().take() else {
            return;
        };
        let now = SystemClock.now();
        for intent in dispatch.intents.drain(..) {
            self.settle(intent.delivery_id, DeliveryOutcome::Failed, now);
        }
        self.deliver_reminders(dispatch);
        self.schedule_reminder_wakeup();
    }

    fn deliver_reminders(self: &Rc<Self>, dispatch: DispatchResult) {
        for missed in &dispatch.missed {
            // 只记录规则 ID 与时刻，不记录标题/正文。
            tracing::info!(
                reminder_id = %missed.reminder_id,
                scheduled_for = %missed.scheduled_for,
                "reminder occurrence outside 24h window"
            );
        }
        let startup = self.reminder_startup_pending.replace(false);
        if dispatch.intents.is_empty() {
            if !dispatch.changed.is_empty() {
                self.invalidate_reminders(&dispatch.changed);
            }
            return;
        }
        let status = {
            let mut notifier = self.reminder_notifier.borrow_mut();
            if notifier.status().state == fastnote_core::NotificationState::Unknown {
                notifier.request_permission();
            }
            notifier.status()
        };
        let now = SystemClock.now();
        if !status.authorized() {
            let code = if status.state == NotificationState::Denied {
                NotificationErrorCode::Denied
            } else {
                NotificationErrorCode::Unavailable
            };
            tracing::warn!(
                error_code = %code,
                reminder_count = dispatch.intents.len(),
                "reminder notification unavailable"
            );
            for intent in dispatch.intents {
                self.settle(intent.delivery_id, DeliveryOutcome::Failed, now);
            }
            self.reminder_fallback_toast(notification_error_message(code));
            self.sync_notification_status();
            return;
        }
        // 启动/唤醒补发以及超过 3 项时统一一条汇总，避免同时轰炸。
        let late = dispatch
            .intents
            .iter()
            .any(|intent| intent.scheduled_for < now - chrono::Duration::minutes(1));
        let mut failure: Option<NotificationErrorCode> = None;
        if startup || late || dispatch.intents.len() > 3 {
            let count = distinct_owners(&dispatch.intents) as u32;
            let request = NotificationRequest {
                id: uuid::Uuid::now_v7().to_string(),
                kind: NotificationKind::Summary { count },
                target: None,
            };
            let outcome = self.reminder_notifier.borrow_mut().submit(&request);
            failure = failure.or(outcome.error_code());
            let settled = outcome_outcome(outcome);
            for intent in dispatch.intents {
                self.settle(intent.delivery_id, settled, now);
            }
        } else {
            for intent in dispatch.intents {
                let kind = if intent.owner.task_id().is_some() {
                    NotificationKind::Task
                } else {
                    NotificationKind::Note
                };
                {
                    let mut targets = self.reminder_targets.borrow_mut();
                    targets.insert(intent.delivery_id.clone(), intent.owner);
                    if targets.len() > 128 {
                        targets.clear();
                        targets.insert(intent.delivery_id.clone(), intent.owner);
                    }
                }
                let request = NotificationRequest {
                    id: intent.delivery_id.clone(),
                    kind,
                    target: Some(intent.owner),
                };
                let outcome = self.reminder_notifier.borrow_mut().submit(&request);
                failure = failure.or(outcome.error_code());
                self.settle(intent.delivery_id, outcome_outcome(outcome), now);
            }
        }
        if let Some(code) = failure {
            tracing::warn!(error_code = %code, "reminder notification submit failed");
            self.reminder_fallback_toast(notification_error_message(code));
        }
        if !dispatch.changed.is_empty() {
            self.invalidate_reminders(&dispatch.changed);
        }
        self.sync_notification_status();
    }

    /// 系统通知失败时的应用内降级；可一键打开到时/错过列表。
    fn reminder_fallback_toast(self: &Rc<Self>, message: &str) {
        self.emit_ui(UiEffect::Toast(ToastRequest {
            kind: ToastKind::Info,
            message: message.to_owned(),
            action: Some(ToastAction {
                label: "查看提醒".to_owned(),
                command: "reminder:feed".to_owned(),
            }),
        }));
    }

    fn settle(
        &self,
        delivery_id: String,
        outcome: DeliveryOutcome,
        now: fastnote_core::DateTime<fastnote_core::Utc>,
    ) {
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        let _ = self.worker.settle_reminder(id, delivery_id, outcome, now);
    }

    /// 提醒变化只刷新对应 owner 的铃铛/详情，不重建正文编辑器。
    pub(super) fn invalidate_reminders(&self, owners: &[ReminderOwner]) {
        for owner in owners {
            if owner.task_id().is_some() {
                self.detail_dirty.set(true);
                self.sync_task_editor();
            }
        }
    }

    /// 打开应用内到时/错过列表；不是第六个导航页面。
    pub(super) fn open_reminder_feed(self: &Rc<Self>) {
        self.reminder_feed_open.set(true);
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_reminder_feed_open(true);
        });
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        if self.worker.query(id, Query::ReminderFeed).is_err() {
            self.notice(
                fastnote_ui::ToastKind::Error,
                "提醒列表读取失败，请稍后重试。",
            );
        }
        self.reminder_feed_request.set(id);
    }

    pub(super) fn reminder_feed_reply(&self, result: QueryResult) {
        let QueryResult::ReminderFeed(entries) = result else {
            return;
        };
        self.reminder_feed.borrow_mut().clone_from(&entries);
        let rows: Vec<ReminderFeedRow> = entries.iter().map(feed_row).collect();
        let _ = self.with_ui(|ui| {
            ui.shell
                .component()
                .set_reminder_feed_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
        });
    }

    pub(super) fn close_reminder_feed(&self) {
        self.reminder_feed_open.set(false);
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_reminder_feed_open(false);
        });
    }

    /// 点击通知/列表后的统一跳转；对象已删除时安全提示。
    pub(super) fn open_reminder_owner(self: &Rc<Self>, owner: ReminderOwner) {
        self.close_reminder_feed();
        self.show_main();
        match owner {
            ReminderOwner::Task(id) => {
                self.dispatch_action("navigate:今日任务".to_owned());
                self.flush_ui_effects();
                self.ensure_current_page_resources();
                self.task_transition(crate::tasks::Transition::Open(id));
            }
            ReminderOwner::Note(id) => {
                self.dispatch_action(format!("navigate:小记?selected={id}"));
                self.flush_ui_effects();
                self.ensure_current_page_resources();
                self.open_note(id, true);
                self.retry_open_note(id);
            }
        }
    }

    /// 页面资源是异步装载的；通知点击后补一次短延迟，避免首次导航尚未投影完。
    fn retry_open_note(self: &Rc<Self>, note: fastnote_core::NoteId) {
        let weak = Rc::downgrade(self);
        slint::Timer::single_shot(Duration::from_millis(120), move || {
            let Some(runtime) = weak.upgrade() else {
                return;
            };
            if runtime.finished.get() || runtime.closing.get() {
                return;
            }
            let page = runtime.controller.borrow().shell_view().page_label;
            let ui_page = runtime
                .with_ui(|ui| ui.shell.component().get_current_page().to_string())
                .unwrap_or_default();
            if page == "小记" && ui_page == "小记" && !runtime.notes.borrow().is_opening_note(note)
            {
                runtime.open_note(note, true);
            }
        });
    }

    pub(super) fn open_reminder_feed_owner(self: &Rc<Self>, value: &str) {
        let owner = match value.split_once(':') {
            Some(("task", id)) => id.parse().ok().map(ReminderOwner::Task),
            Some(("note", id)) => id.parse().ok().map(ReminderOwner::Note),
            _ => None,
        };
        match owner {
            Some(owner) => self.open_reminder_owner(owner),
            None => self.notice(fastnote_ui::ToastKind::Info, "内容已不存在。"),
        }
    }

    /// 平台点击回传；单条通知直达任务/小记，汇总通知打开列表。
    pub(super) fn poll_notification_click(self: &Rc<Self>) {
        let Some(id) = self.reminder_notifier.borrow_mut().poll_activation() else {
            return;
        };
        let owner = self.reminder_targets.borrow_mut().remove(&id);
        match owner {
            Some(owner) => self.open_reminder_owner(owner),
            None => {
                self.show_main();
                self.open_reminder_feed();
            }
        }
    }

    /// 设置/编辑器读取的系统通知状态。
    pub(super) fn notification_status(&self) -> fastnote_core::NotificationStatus {
        self.reminder_notifier.borrow().status()
    }

    /// 设置「系统通知」卡片只展示系统事实，不持久化授权布尔。
    pub(super) fn sync_notification_status(&self) {
        let status = self.notification_status();
        let hint = notification_hint(&status);
        let (label, tone, help) = match status.state {
            fastnote_core::NotificationState::Authorized => (
                "已允许",
                1,
                "系统已允许通知。提醒仅在 FastNote 运行时投递；完全退出后暂停，下次启动补发最近 24 小时错过项。点击通知可定位目标。"
                    .to_owned(),
            ),
            fastnote_core::NotificationState::Denied => (
                "已关闭",
                3,
                status
                    .reason
                    .map(|reason| format!("{reason} 提醒仍会保存，可在“查看提醒记录”中查看。"))
                    .unwrap_or_else(|| {
                        "Windows 已关闭 FastNote 通知。提醒仍会保存，可在“查看提醒记录”中查看。"
                            .to_owned()
                    }),
            ),
            fastnote_core::NotificationState::Unavailable => (
                "不可用",
                2,
                status
                    .reason
                    .map(|reason| format!("{reason} 提醒仍会保存，可在应用内查看。"))
                    .unwrap_or_else(|| {
                        "系统通知服务不可用；提醒仍会保存，可在应用内查看。".to_owned()
                    }),
            ),
            fastnote_core::NotificationState::Unknown => (
                "未知",
                0,
                "正在读取 Windows 通知状态。提醒仅在 FastNote 运行时投递。".to_owned(),
            ),
        };
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_notification_status(label.into());
            w.set_notification_tone(tone);
            w.set_notification_help(help.into());
            // 对应 NotificationStateChanged：权限/能力变化后同步设置与已打开的编辑器。
            if w.get_reminder_open() {
                w.set_reminder_notification_hint(hint.clone().into());
            }
        });
    }

    /// 重新读取系统通知状态；设置页手动刷新与首次进入时使用。
    pub(super) fn refresh_notification_status(&self) {
        self.sync_notification_status();
    }

    /// 打开 Windows 通知设置页。
    pub(super) fn open_notification_settings(&self) {
        if !fastnote_platform::open_notification_settings() {
            self.notice(
                fastnote_ui::ToastKind::Error,
                "无法打开系统通知设置，请手动打开 Windows 设置。",
            );
        }
    }

    /// 测试通知不创建持久规则，也不消耗 occurrence。
    pub(super) fn test_notification(self: &Rc<Self>) {
        self.poll_notification_click();
        let status = {
            let mut notifier = self.reminder_notifier.borrow_mut();
            notifier.request_permission()
        };
        if !status.authorized() {
            let code = if status.state == NotificationState::Denied {
                NotificationErrorCode::Denied
            } else {
                NotificationErrorCode::Unavailable
            };
            self.notice(
                fastnote_ui::ToastKind::Error,
                notification_error_message(code),
            );
            return;
        }
        let request = NotificationRequest {
            id: uuid::Uuid::now_v7().to_string(),
            kind: NotificationKind::Task,
            target: None,
        };
        match self.reminder_notifier.borrow_mut().submit(&request) {
            NotificationOutcome::Submitted => {
                self.notice(fastnote_ui::ToastKind::Info, "测试通知已提交");
            }
            outcome => {
                let code = outcome
                    .error_code()
                    .unwrap_or(NotificationErrorCode::Failed);
                self.notice(
                    fastnote_ui::ToastKind::Error,
                    notification_error_message(code),
                );
            }
        }
        self.sync_notification_status();
    }
}

fn feed_row(entry: &ReminderFeedEntry) -> ReminderFeedRow {
    let local = SystemClock.local_datetime(entry.scheduled_for);
    let kind = if entry.owner.is_some_and(|owner| owner.task_id().is_some()) {
        "任务"
    } else {
        "小记"
    };
    let status = match entry.outcome {
        DeliveryOutcome::Claimed => "领取中",
        DeliveryOutcome::Submitted => "已提交系统通知",
        DeliveryOutcome::Failed => "投递失败",
        DeliveryOutcome::Missed => "错过的提醒",
        DeliveryOutcome::Suppressed => "目标已失效",
    };
    let owner = entry
        .owner
        .map(|owner| match owner {
            ReminderOwner::Task(id) => format!("task:{id}"),
            ReminderOwner::Note(id) => format!("note:{id}"),
        })
        .unwrap_or_default();
    ReminderFeedRow {
        kind: kind.into(),
        time: format!("{} {}", local.date(), local.time().format("%H:%M")).into(),
        status: status.into(),
        owner: owner.into(),
    }
}

fn distinct_owners(intents: &[fastnote_core::ReminderIntent]) -> usize {
    let mut owners: Vec<ReminderOwner> = intents.iter().map(|intent| intent.owner).collect();
    owners.sort_by_key(|owner| match owner {
        ReminderOwner::Task(id) => (0u8, id.to_string()),
        ReminderOwner::Note(id) => (1u8, id.to_string()),
    });
    owners.dedup();
    owners.len()
}

fn outcome_outcome(outcome: NotificationOutcome) -> DeliveryOutcome {
    match outcome {
        NotificationOutcome::Submitted => DeliveryOutcome::Submitted,
        NotificationOutcome::Denied
        | NotificationOutcome::Unavailable
        | NotificationOutcome::Failed => DeliveryOutcome::Failed,
    }
}

/// 稳定通知错误码到用户文案；错误码本身进入日志，正文不进入。
fn notification_error_message(code: NotificationErrorCode) -> &'static str {
    match code {
        NotificationErrorCode::Denied => "系统通知未获允许；提醒已记录，可在“查看提醒记录”中查看。",
        NotificationErrorCode::Unavailable => "系统通知服务不可用；提醒已记录，可在应用内查看。",
        NotificationErrorCode::Failed => "系统通知提交失败；提醒已记录，可在“查看提醒记录”中查看。",
    }
}

/// 编辑器常驻提示；与设置卡片共享同一系统事实，不持久化。
pub(super) fn notification_hint(status: &NotificationStatus) -> String {
    match status.state {
        NotificationState::Denied => status
            .reason
            .clone()
            .map(|reason| format!("{reason} 提醒仍会保存，但系统通知未获允许。"))
            .unwrap_or_else(|| "系统通知未获允许；提醒仍会保存。".to_owned()),
        NotificationState::Unavailable => status
            .reason
            .clone()
            .map(|reason| format!("{reason} 提醒仍会保存，但系统通知不可用。"))
            .unwrap_or_else(|| "系统通知服务不可用；提醒仍会保存。".to_owned()),
        _ => String::new(),
    }
}
