//! REM-01 §3.1：提醒弹层的应用侧状态、校验与命令投递。
//!
//! UI 只保存草稿；确认时才提交 UpsertReminder，所有字段由应用层严格解析。

use std::rc::Rc;

use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use fastnote_core::{
    Command, DeliveryOutcome, NotificationPort, Query, QueryResult, Reminder, ReminderId,
    ReminderOwner, ReminderSchedule, ReminderState, TaskClock, UpsertReminder,
};
use fastnote_store::TaskStoreError;
use fastnote_ui::{storage_message, task_error_message, ToastKind};

use crate::clock::SystemClock;
use crate::desktop::runtime::Runtime;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum ReminderOperation {
    #[default]
    Upsert,
    Pause,
    Resume,
    Delete,
}

#[derive(Default)]
pub(super) struct ReminderUi {
    pub owner: Option<ReminderOwner>,
    pub rule: Option<Reminder>,
    pub query_id: u64,
    pub command_id: u64,
    pub label_query_id: u64,
    pub label_owner: Option<ReminderOwner>,
    pub operation: ReminderOperation,
    pub busy: bool,
    pub error: String,
}

impl Runtime {
    pub(in crate::desktop) fn connect_reminder_ui(self: &Rc<Self>) {
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.on_task_reminder_open({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.open_task_reminder();
                    }
                }
            });
            window.on_note_reminder_open({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.open_note_reminder();
                    }
                }
            });
            window.on_reminder_kind_changed({
                let weak = self.ui_target();
                move |value| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.set_reminder_kind(value);
                    }
                }
            });
            window.on_reminder_datetime({
                let weak = self.ui_target();
                move |date, hour, minute| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.select_reminder_datetime(date, hour, minute);
                    }
                }
            });
            window.on_reminder_datetime_cleared({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.clear_reminder_datetime();
                    }
                }
            });
            window.on_reminder_weekday_changed({
                let weak = self.ui_target();
                move |value| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.set_reminder_weekday(value);
                    }
                }
            });
            window.on_reminder_confirm({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.confirm_reminder();
                    }
                }
            });
            window.on_reminder_pause({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.pause_reminder();
                    }
                }
            });
            window.on_reminder_resume({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.resume_reminder();
                    }
                }
            });
            window.on_reminder_delete({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.delete_reminder();
                    }
                }
            });
            window.on_reminder_cancel({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.close_reminder();
                    }
                }
            });
            window.on_notification_feed({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.open_reminder_feed();
                    }
                }
            });
            window.on_notification_open_settings({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.open_notification_settings();
                    }
                }
            });
            window.on_notification_refresh({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.refresh_notification_status();
                    }
                }
            });
            window.on_reminder_feed_close({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.close_reminder_feed();
                    }
                }
            });
            window.on_reminder_feed_open_owner({
                let weak = self.ui_target();
                move |value| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.open_reminder_feed_owner(value.as_str());
                    }
                }
            });
            window.on_notification_test({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.test_notification();
                    }
                }
            });
        });
    }

    /// Some(true)=弹层查询；Some(false)=抽屉/铃铛标签查询。
    pub(super) fn reminder_query_target(&self, id: u64) -> Option<bool> {
        let state = self.reminder_ui.borrow();
        if state.query_id == id && id != 0 {
            Some(true)
        } else if state.label_query_id == id && id != 0 {
            Some(false)
        } else {
            None
        }
    }

    pub(super) fn is_reminder_command(&self, id: u64) -> bool {
        self.reminder_ui.borrow().command_id == id && id != 0
    }

    pub(super) fn open_task_reminder(self: &Rc<Self>) {
        let id = self
            .tasks
            .borrow()
            .editor
            .as_ref()
            .map(|editor| editor.detail.task.id);
        match id {
            Some(id) => self.open_reminder(ReminderOwner::Task(id)),
            None => self.notice(ToastKind::Info, "请先打开一个任务。"),
        }
    }

    pub(super) fn open_note_reminder(self: &Rc<Self>) {
        let id = self.notes.borrow().current_note_id();
        match id {
            Some(id) => self.open_reminder(ReminderOwner::Note(id)),
            None => self.notice(ToastKind::Info, "请先选择一条小记。"),
        }
    }

    fn open_reminder(self: &Rc<Self>, owner: ReminderOwner) {
        if !self.task_kernel_available() {
            return;
        }
        if let Some(task_id) = owner.task_id() {
            let tasks = self.tasks.borrow();
            if let Some(editor) = tasks
                .editor
                .as_ref()
                .filter(|editor| editor.detail.task.id == task_id)
            {
                if !crate::desktop::tasks::view::reminder_editable(&editor.detail) {
                    drop(tasks);
                    self.notice(
                        ToastKind::Info,
                        "阶段、已完成任务或归档计划中的提醒为只读。",
                    );
                    return;
                }
            }
        }
        let now = SystemClock.now();
        let local = SystemClock.local_datetime(now);
        let seed = (local + chrono::Duration::minutes(1))
            .with_second(0)
            .unwrap_or(local)
            .with_nanosecond(0)
            .unwrap_or(local);
        let today = date_struct(local.date());
        let mut ui = self.reminder_ui.borrow_mut();
        ui.owner = Some(owner);
        ui.rule = None;
        ui.busy = true;
        ui.error.clear();
        let owner_label = if owner.task_id().is_some() {
            "任务"
        } else {
            "小记"
        };
        let status = self.notification_status();
        let notification_hint = super::reminders::notification_hint(&status);
        let (date, time, weekday) = (
            seed.date().format("%Y-%m-%d").to_string(),
            seed.time().format("%H:%M").to_string(),
            seed.date().weekday().num_days_from_monday() as i32,
        );
        drop(ui);
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_reminder_open(true);
            window.set_reminder_owner_label(owner_label.into());
            window.set_reminder_kind(0);
            window.set_reminder_date(date.into());
            window.set_reminder_time(time.into());
            window.set_reminder_weekday(weekday);
            window.set_reminder_seed_date(date_struct(seed.date()));
            window.set_reminder_seed_hour(seed.time().hour() as i32);
            window.set_reminder_seed_minute(seed.time().minute() as i32);
            window.set_reminder_picker_today(today);
            window.set_reminder_has_rule(false);
            window.set_reminder_rule_state(0);
            window.set_reminder_next("".into());
            window.set_reminder_status("".into());
            window.set_reminder_notification_hint(notification_hint.into());
            window.set_reminder_error("".into());
            window.set_reminder_busy(true);
        });
        self.refresh_reminder_preview();
        let id = self.next_id();
        if self.worker.query(id, Query::ReminderFor { owner }).is_err() {
            self.reminder_ui.borrow_mut().busy = false;
            self.set_reminder_busy(false);
            self.set_reminder_error("提醒读取队列不可用，请稍后重试。");
            return;
        }
        self.reminder_ui.borrow_mut().query_id = id;
    }

    pub(super) fn reminder_for_reply(self: &Rc<Self>, result: Result<QueryResult, TaskStoreError>) {
        let mut state = self.reminder_ui.borrow_mut();
        state.busy = false;
        match result {
            Ok(QueryResult::Reminder(rule)) => {
                state.rule = rule;
                let owner = state.owner;
                drop(state);
                let rule = self.reminder_ui.borrow().rule.clone();
                self.project_reminder(rule.as_ref());
                if let Some(owner) = owner {
                    self.apply_reminder_label(owner, rule.as_ref());
                }
                self.set_reminder_busy(false);
            }
            Ok(_) => {
                drop(state);
                self.set_reminder_error("提醒读取结果异常，请重试。");
                self.set_reminder_busy(false);
            }
            Err(error) => {
                drop(state);
                self.set_reminder_error(reminder_error_message(&error));
                self.set_reminder_busy(false);
            }
        }
    }

    pub(super) fn reminder_label_reply(&self, result: Result<QueryResult, TaskStoreError>) {
        let owner = self.reminder_ui.borrow().label_owner;
        let Some(owner) = owner else {
            return;
        };
        let rule = match result {
            Ok(QueryResult::Reminder(rule)) => rule,
            _ => None,
        };
        self.apply_reminder_label(owner, rule.as_ref());
    }

    fn project_reminder(self: &Rc<Self>, rule: Option<&Reminder>) {
        let Some(rule) = rule else {
            let _ = self.with_ui(|ui| {
                let w = ui.shell.component();
                w.set_reminder_has_rule(false);
                w.set_reminder_rule_state(0);
                w.set_reminder_next("确认后创建提醒。".into());
            });
            return;
        };
        let kind = match rule.schedule {
            ReminderSchedule::Once { .. } => 0,
            ReminderSchedule::Daily { .. } => 1,
            ReminderSchedule::Weekly { .. } => 2,
        };
        let local = SystemClock.local_datetime(SystemClock.now());
        let (date, time, weekday) = match rule.schedule {
            ReminderSchedule::Once { date, time } => (
                date.format("%Y-%m-%d").to_string(),
                time.format("%H:%M").to_string(),
                local.date().weekday().num_days_from_monday() as i32,
            ),
            ReminderSchedule::Daily { time } => (
                local.date().format("%Y-%m-%d").to_string(),
                time.format("%H:%M").to_string(),
                local.date().weekday().num_days_from_monday() as i32,
            ),
            ReminderSchedule::Weekly { weekday, time } => (
                local.date().format("%Y-%m-%d").to_string(),
                time.format("%H:%M").to_string(),
                weekday.num_days_from_monday() as i32,
            ),
        };
        let next = rule.next_fire_at.map(|at| {
            let local = SystemClock.local_datetime(at);
            format!(
                "下次：{} {}（{}）",
                local.date(),
                local.time().format("%H:%M"),
                repeat_label(rule.schedule)
            )
        });
        let rule_state = match rule.state {
            ReminderState::Active => 0,
            ReminderState::Paused => 1,
            ReminderState::Finished => 2,
        };
        let seed = fastnote_ui::task_datetime_seed(&date, &time, local);
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_reminder_kind(kind);
            w.set_reminder_date(date.into());
            w.set_reminder_time(time.into());
            w.set_reminder_weekday(weekday);
            w.set_reminder_seed_date(seed.date);
            w.set_reminder_seed_hour(seed.hour);
            w.set_reminder_seed_minute(seed.minute);
            w.set_reminder_picker_today(date_struct(local.date()));
            w.set_reminder_has_rule(true);
            w.set_reminder_rule_state(rule_state);
            w.set_reminder_next(next.unwrap_or_default().into());
            w.set_reminder_status(reminder_status_label(rule).into());
        });
    }

    fn apply_reminder_label(&self, owner: ReminderOwner, rule: Option<&Reminder>) {
        let (label, status) = match rule {
            Some(rule) => (reminder_display_label(rule), reminder_status_label(rule)),
            None => ("未设置".to_owned(), ""),
        };
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            if owner.task_id().is_some() {
                w.set_task_reminder_label(label.into());
                w.set_task_reminder_status(status.into());
            } else {
                w.set_note_reminder_label(label.into());
                w.set_note_reminder_status(status.into());
            }
        });
    }

    pub(super) fn request_reminder_label(self: &Rc<Self>, owner: ReminderOwner) {
        let id = self.next_id();
        if self.worker.query(id, Query::ReminderFor { owner }).is_err() {
            return;
        }
        let mut state = self.reminder_ui.borrow_mut();
        state.label_query_id = id;
        state.label_owner = Some(owner);
    }

    pub(super) fn confirm_reminder(self: &Rc<Self>) {
        if self.reminder_ui.borrow().busy {
            return;
        }
        let input = self.with_ui(|ui| {
            let w = ui.shell.component();
            (
                w.get_reminder_kind(),
                w.get_reminder_date().to_string(),
                w.get_reminder_time().to_string(),
                w.get_reminder_weekday(),
            )
        });
        let Some((kind, date, time, weekday)) = input else {
            return;
        };
        let schedule = match parse_schedule(kind, &date, &time, weekday) {
            Ok(schedule) => schedule,
            Err(message) => {
                self.set_reminder_error(message);
                return;
            }
        };
        let owner = self.reminder_ui.borrow().owner;
        let Some(owner) = owner else {
            return;
        };
        let existing = self.reminder_ui.borrow().rule.as_ref().map(|rule| rule.id);
        let id = match existing {
            Some(id) => id,
            None => match ReminderId::try_from(uuid::Uuid::now_v7()) {
                Ok(id) => id,
                Err(_) => {
                    self.set_reminder_error("无法生成提醒标识，请重试。");
                    return;
                }
            },
        };
        self.send_reminder(
            Command::UpsertReminder {
                id,
                input: UpsertReminder { owner, schedule },
            },
            ReminderOperation::Upsert,
        );
    }

    pub(super) fn pause_reminder(self: &Rc<Self>) {
        self.with_rule_command(ReminderOperation::Pause, Command::PauseReminder);
    }

    pub(super) fn resume_reminder(self: &Rc<Self>) {
        self.with_rule_command(ReminderOperation::Resume, Command::ResumeReminder);
    }

    pub(super) fn delete_reminder(self: &Rc<Self>) {
        self.with_rule_command(ReminderOperation::Delete, Command::DeleteReminder);
    }

    fn with_rule_command(
        self: &Rc<Self>,
        operation: ReminderOperation,
        make: impl FnOnce(ReminderId) -> Command,
    ) {
        let id = self.reminder_ui.borrow().rule.as_ref().map(|rule| rule.id);
        let Some(id) = id else {
            self.set_reminder_error("尚无可操作的提醒。");
            return;
        };
        self.send_reminder(make(id), operation);
    }

    fn send_reminder(self: &Rc<Self>, command: Command, operation: ReminderOperation) {
        let id = self.next_id();
        if self.worker.execute(id, command, "reminder").is_err() {
            self.set_reminder_error("提醒保存队列不可用，请稍后重试。");
            return;
        }
        let mut state = self.reminder_ui.borrow_mut();
        state.command_id = id;
        state.operation = operation;
        state.busy = true;
        state.error.clear();
        drop(state);
        self.set_reminder_busy(true);
        self.set_reminder_error("");
    }

    pub(super) fn reminder_command_reply(
        self: &Rc<Self>,
        result: Result<fastnote_core::CommandResult, TaskStoreError>,
    ) {
        let (owner, operation) = {
            let state = self.reminder_ui.borrow();
            (state.owner, state.operation)
        };
        self.reminder_ui.borrow_mut().busy = false;
        self.set_reminder_busy(false);
        match result {
            Ok(_) => {
                let Some(owner) = owner else {
                    return;
                };
                if operation == ReminderOperation::Delete {
                    if owner.note_id().is_some() {
                        self.load_notes();
                    }
                    self.apply_reminder_label(owner, None);
                    self.notice(ToastKind::Info, "已删除提醒");
                    self.close_reminder();
                } else {
                    let mut notification_allowed = true;
                    if operation == ReminderOperation::Upsert {
                        notification_allowed = self
                            .reminder_notifier
                            .borrow_mut()
                            .request_permission()
                            .authorized();
                        self.sync_notification_status();
                    }
                    if owner.note_id().is_some() {
                        // 提醒标记来自目录投影；保存后重读目录，避免旧树缓存。
                        self.load_notes();
                    }
                    if notification_allowed {
                        self.notice(ToastKind::Info, "提醒已保存");
                    } else {
                        self.notice(
                            ToastKind::Warning,
                            "提醒已保存，但系统通知未获允许；可在设置中打开系统通知。",
                        );
                    }
                    self.request_reminder_label(owner);
                    self.close_reminder();
                }
            }
            Err(error) => {
                self.set_reminder_error(reminder_error_message(&error));
            }
        }
    }

    pub(super) fn close_reminder(self: &Rc<Self>) {
        self.reminder_ui.borrow_mut().owner = None;
        self.reminder_ui.borrow_mut().busy = false;
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_reminder_open(false);
            w.set_reminder_busy(false);
        });
    }

    pub(super) fn select_reminder_datetime(
        self: &Rc<Self>,
        date: fastnote_ui::Date,
        hour: i32,
        minute: i32,
    ) {
        let Some(date) = naive_date(date) else {
            self.set_reminder_error("日期超出支持范围。");
            return;
        };
        let Some(time) = minute_time(hour, minute) else {
            self.set_reminder_error("时间超出支持范围。");
            return;
        };
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_reminder_date(date.format("%Y-%m-%d").to_string().into());
            w.set_reminder_time(time.format("%H:%M").to_string().into());
            w.set_reminder_seed_date(date_struct(date));
            w.set_reminder_seed_hour(hour);
            w.set_reminder_seed_minute(minute);
            w.set_reminder_status("".into());
        });
        self.refresh_reminder_preview();
    }

    pub(super) fn clear_reminder_datetime(self: &Rc<Self>) {
        let local = SystemClock.local_datetime(SystemClock.now());
        let date = (local + chrono::Duration::minutes(1)).date();
        let time = (local + chrono::Duration::minutes(1))
            .time()
            .with_second(0)
            .unwrap_or(local.time())
            .with_nanosecond(0)
            .unwrap_or(local.time());
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_reminder_date(date.format("%Y-%m-%d").to_string().into());
            w.set_reminder_time(time.format("%H:%M").to_string().into());
            w.set_reminder_seed_date(date_struct(date));
            w.set_reminder_seed_hour(time.hour() as i32);
            w.set_reminder_seed_minute(time.minute() as i32);
            w.set_reminder_status("".into());
        });
        self.refresh_reminder_preview();
    }

    pub(super) fn set_reminder_kind(self: &Rc<Self>, value: i32) {
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_reminder_kind(value);
            w.set_reminder_status("".into());
        });
        self.refresh_reminder_preview();
    }

    pub(super) fn set_reminder_weekday(self: &Rc<Self>, value: i32) {
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_reminder_weekday(value);
            w.set_reminder_status("".into());
        });
        self.refresh_reminder_preview();
    }

    /// 组合编辑草稿的即时预览；不写入规则，也不触发临时排程。
    fn refresh_reminder_preview(self: &Rc<Self>) {
        let fields = self.with_ui(|ui| {
            let w = ui.shell.component();
            (
                w.get_reminder_kind(),
                w.get_reminder_date().to_string(),
                w.get_reminder_time().to_string(),
                w.get_reminder_weekday(),
            )
        });
        let Some((kind, date, time, weekday)) = fields else {
            return;
        };
        let text = match parse_schedule(kind, &date, &time, weekday) {
            Ok(schedule) => {
                let now = SystemClock.now();
                let local = SystemClock.local_datetime(now);
                match schedule.next_fire(now, local, crate::clock::resolve_local) {
                    Some(at) => {
                        let local = SystemClock.local_datetime(at);
                        format!(
                            "下次：{} {}（{}）",
                            local.date(),
                            local.time().format("%H:%M"),
                            repeat_label(schedule)
                        )
                    }
                    None => "该次时间已过；单次提醒需选择未来时间。".to_owned(),
                }
            }
            Err(message) => message.to_owned(),
        };
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_reminder_next(text.into());
        });
    }

    fn set_reminder_error(&self, message: impl Into<String>) {
        let message = message.into();
        self.reminder_ui.borrow_mut().error = message.clone();
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_reminder_error(message.into());
        });
    }

    fn set_reminder_busy(&self, value: bool) {
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_reminder_busy(value);
        });
    }

    fn next_id(&self) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        id
    }
}

fn date_struct(date: NaiveDate) -> fastnote_ui::Date {
    fastnote_ui::Date {
        year: date.year(),
        month: date.month() as i32,
        day: date.day() as i32,
    }
}

fn naive_date(date: fastnote_ui::Date) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(
        date.year,
        u32::try_from(date.month).ok()?,
        u32::try_from(date.day).ok()?,
    )
}

fn minute_time(hour: i32, minute: i32) -> Option<NaiveTime> {
    NaiveTime::from_hms_opt(u32::try_from(hour).ok()?, u32::try_from(minute).ok()?, 0)
}

fn parse_schedule(
    kind: i32,
    date: &str,
    time: &str,
    weekday: i32,
) -> Result<ReminderSchedule, &'static str> {
    let time = parse_time(time)?;
    match kind {
        0 => {
            let date = NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .ok()
                .filter(|parsed| parsed.format("%Y-%m-%d").to_string() == date)
                .ok_or("日期格式应为 YYYY-MM-DD。")?;
            Ok(ReminderSchedule::Once { date, time })
        }
        1 => Ok(ReminderSchedule::Daily { time }),
        2 => {
            let weekday = match weekday {
                0 => chrono::Weekday::Mon,
                1 => chrono::Weekday::Tue,
                2 => chrono::Weekday::Wed,
                3 => chrono::Weekday::Thu,
                4 => chrono::Weekday::Fri,
                5 => chrono::Weekday::Sat,
                6 => chrono::Weekday::Sun,
                _ => return Err("请选择星期。"),
            };
            Ok(ReminderSchedule::Weekly { weekday, time })
        }
        _ => Err("请选择重复方式。"),
    }
}

fn parse_time(value: &str) -> Result<NaiveTime, &'static str> {
    let parsed = NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| "时间格式应为 HH:MM。")?;
    if parsed.format("%H:%M").to_string() != value || parsed.second() != 0 {
        return Err("时间格式应为 HH:MM。");
    }
    Ok(parsed)
}

fn repeat_label(schedule: ReminderSchedule) -> &'static str {
    match schedule {
        ReminderSchedule::Once { .. } => "单次",
        ReminderSchedule::Daily { .. } => "每天",
        ReminderSchedule::Weekly { .. } => "每周",
    }
}

fn reminder_display_label(rule: &Reminder) -> String {
    if let Some(at) = rule.next_fire_at {
        let local = SystemClock.local_datetime(at);
        format!(
            "{} {}（{}）",
            local.date(),
            local.time().format("%H:%M"),
            repeat_label(rule.schedule)
        )
    } else {
        schedule_label(rule.schedule)
    }
}

fn reminder_status_label(rule: &Reminder) -> &'static str {
    match rule.state {
        ReminderState::Paused => "已暂停",
        ReminderState::Finished => "已结束",
        ReminderState::Active => match rule.latest_delivery {
            Some(DeliveryOutcome::Failed) => "投递失败",
            Some(DeliveryOutcome::Missed) => "已错过",
            Some(DeliveryOutcome::Suppressed) => "目标失效",
            _ => "",
        },
    }
}

fn schedule_label(schedule: ReminderSchedule) -> String {
    match schedule {
        ReminderSchedule::Once { date, time } => {
            format!("{} {}", date.format("%Y-%m-%d"), time.format("%H:%M"))
        }
        ReminderSchedule::Daily { time } => format!("每天 {}", time.format("%H:%M")),
        ReminderSchedule::Weekly { weekday, time } => {
            let names = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
            format!(
                "{} {}",
                names[weekday.num_days_from_monday() as usize],
                time.format("%H:%M")
            )
        }
    }
}

fn reminder_error_message(error: &TaskStoreError) -> String {
    if let Some(domain) = error.reminder_domain_error() {
        return match domain {
            fastnote_core::ReminderError::Invalid => {
                "提醒时间无效，或单次时间已过；请重新选择未来时间。".to_owned()
            }
            fastnote_core::ReminderError::Owner => {
                "该对象当前不能设置提醒（阶段、已完成任务或归档计划）。".to_owned()
            }
            fastnote_core::ReminderError::NotFound => "提醒已不存在。".to_owned(),
            fastnote_core::ReminderError::Conflict => "提醒已被修改，请重新加载后再试。".to_owned(),
        };
    }
    if let Some(domain) = error.domain_error() {
        return task_error_message(domain).to_owned();
    }
    if let Some(storage) = error.storage_error() {
        return format!(
            "{}\n日志 ID：{}",
            storage_message(storage.code()),
            storage.log_id()
        );
    }
    "提醒保存失败，请稍后重试。".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_schedule_is_strict_and_supports_three_kinds() {
        assert_eq!(
            parse_schedule(0, "2026-11-25", "09:30", 0).unwrap(),
            ReminderSchedule::Once {
                date: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(),
                time: NaiveTime::from_hms_opt(9, 30, 0).unwrap()
            }
        );
        assert_eq!(
            parse_schedule(1, "ignored", "00:00", 3).unwrap(),
            ReminderSchedule::Daily {
                time: NaiveTime::from_hms_opt(0, 0, 0).unwrap()
            }
        );
        assert_eq!(
            parse_schedule(2, "ignored", "23:59", 6).unwrap(),
            ReminderSchedule::Weekly {
                weekday: chrono::Weekday::Sun,
                time: NaiveTime::from_hms_opt(23, 59, 0).unwrap()
            }
        );
    }

    #[test]
    fn test_parse_schedule_rejects_invalid_components() {
        for (kind, date, time, weekday) in [
            (0, "2026-02-29", "09:00", 0),
            (0, "2026-1-1", "09:00", 0),
            (1, "", "9:00", 0),
            (1, "", "24:00", 0),
            (2, "", "09:00", 7),
            (3, "", "09:00", 0),
        ] {
            assert!(parse_schedule(kind, date, time, weekday).is_err());
        }
    }

    #[test]
    fn test_schedule_labels_are_localized_and_use_iso_weekdays() {
        assert_eq!(
            schedule_label(ReminderSchedule::Daily {
                time: NaiveTime::from_hms_opt(9, 0, 0).unwrap()
            }),
            "每天 09:00"
        );
        assert_eq!(
            schedule_label(ReminderSchedule::Weekly {
                weekday: chrono::Weekday::Mon,
                time: NaiveTime::from_hms_opt(8, 5, 0).unwrap()
            }),
            "周一 08:05"
        );
    }
}
