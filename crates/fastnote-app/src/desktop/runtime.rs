pub(super) mod session;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use crossbeam_channel::{bounded, Receiver, TrySendError};
use fastnote_core::{
    BallPosition, DesktopSetting, DesktopSettings, DispatchResult, EntryMode, QueryResult,
    ReminderOwner, ResolvedGeometry, WindowGeometry,
};
use fastnote_platform::{
    install_event_handlers, InstanceGuard, InstanceMessage, NativeEvent, NativeWindowHandle,
    WindowsThemeMonitor, WindowsTray,
};
use fastnote_ui::{BallMenuWindow, FloatingBall, RetainedFeedback, ToastKind, ToastRequest};
use slint::Timer;

use crate::tasks::{TaskSession, UiEpoch};
use crate::{
    clock::{ClockTracker, SystemClock},
    controller::AppController,
};

use super::effects::{DesktopFeedback, PendingEffects, UiEffect};
use super::gesture::BallDrag;
use super::lease::UiLease;
use super::presentation::Presentation;
use super::theme::ThemeState;
use super::ui_session::{with_session, UiSession};
use super::wakeup::{make_wakeup, register};
use super::window_frame::WindowFrameState;
use super::worker::{DbWorker, Reply};

pub(super) enum Completion {
    Background,
    Close { exit: bool },
}

pub(super) struct PendingWrite {
    pub changes: Vec<DesktopSetting>,
    pub completion: Completion,
}

pub(super) struct Runtime {
    pub board: RefCell<super::board::BoardSession>,
    pub ui: RefCell<Option<UiSession>>,
    pub ui_epoch: Cell<UiEpoch>,
    pub ui_lease: RefCell<UiLease>,
    pub hot_lease_timer: Timer,
    pub retained_feedback: RefCell<Option<RetainedFeedback>>,
    pub main_native: Cell<Option<NativeWindowHandle>>,
    /// 实际 hide 成功即记录，入口显示/重模型清理的耗时不能额外延长 120 秒。
    pub ui_hidden_at: Cell<Option<u64>>,
    pub pending_effects: RefCell<PendingEffects>,
    pub desktop_feedback: RefCell<DesktopFeedback>,
    pub ball: FloatingBall,
    pub menu: BallMenuWindow,
    pub controller: RefCell<AppController<SystemClock>>,
    pub settings: RefCell<DesktopSettings>,
    pub settings_session: RefCell<super::settings::SettingsSession>,
    /// SET-03：关于页更新区的演示状态与两个界面计时器。
    pub about_update: RefCell<super::about_update::DemoUpdate>,
    pub about_check_timer: Timer,
    pub about_download_timer: Timer,
    pub data: RefCell<super::data::DataSession>,
    pub disk_space: Cell<Option<u64>>,
    pub theme: RefCell<ThemeState>,
    pub theme_monitor: RefCell<Option<WindowsThemeMonitor>>,
    pub worker: DbWorker,
    pub native: Receiver<NativeEvent>,
    pub tray: RefCell<Option<WindowsTray>>,
    pub hotkeys: RefCell<super::settings::hotkeys::GlobalHotkeys>,
    pub entry: Cell<Option<EntryMode>>,
    /// 便携/未安装运行时禁用开机启动开关与托盘勾选项。
    pub autostart_available: Cell<bool>,
    /// 启动期系统自启修复每次运行最多一次。
    pub autostart_checked: Cell<bool>,
    pub ready: Cell<bool>,
    pub initialized: Cell<bool>,
    pub hidden_start: bool,
    pub restored_notice: Cell<bool>,
    pub imported_notice: Cell<bool>,
    pub started: std::time::Instant,
    pub presentation: Cell<Presentation>,
    pub busy: Cell<bool>,
    pub closing: Cell<bool>,
    pub finished: Cell<bool>,
    pub force_allowed: Cell<bool>,
    pub preference_repair: Cell<bool>,
    pub save_failed: Cell<bool>,
    pub geometry: Cell<Option<WindowGeometry>>,
    pub restore: Cell<Option<ResolvedGeometry>>,
    pub ball_position: RefCell<Option<BallPosition>>,
    pub geometry_timer: Timer,
    pub ball_idle_timer: Timer,
    /// ENTRY-01 §3.1：出现首帧延迟与淡出后的隐藏计时。
    pub ball_fade_timer: Timer,
    /// 淡出期间忽略指针与悬停，避免重新启动闲置计时。
    pub ball_fading_out: Cell<bool>,
    /// 已设置过大图标的 HWND；窗口重建后 HWND 变化，用于避免每次 Resized 重复设置。
    pub main_icon: Cell<isize>,
    pub main_caption: Cell<isize>,
    /// 原生外沿的最近配置；窗口重建时清空，不能只按 HWND 数值去重。
    pub main_frame: Cell<Option<WindowFrameState>>,
    pub menu_open: Cell<bool>,
    pub ball_native_pending: Cell<bool>,
    pub menu_native_pending: Cell<bool>,
    pub drag: RefCell<Option<BallDrag>>,
    pub next_id: Cell<u64>,
    pub pending: RefCell<HashMap<u64, PendingWrite>>,
    pub tasks: RefCell<TaskSession>,
    pub calendar: RefCell<super::calendar::CalendarSession>,
    pub capture: RefCell<Option<super::capture::CaptureSession>>,
    pub focus_task_when_today: Cell<bool>,
    /// 无会话导航及后续任务事件只失效，进入今日页时再查询。
    pub today_dirty: Cell<bool>,
    /// 当前详情在无会话时只记录失效，保存确认仍由内核处理。
    pub detail_dirty: Cell<bool>,
    /// Q-SHELL-10：复用既有日期检测，随内核常驻而非随页面停止。
    pub task_day_timer: Timer,
    /// 无 UI 时仍保留单个 UTC/本地日期观察，检测跨日、时区和时钟回拨。
    pub task_clock: RefCell<ClockTracker>,
    pub task_syncing: Cell<bool>,
    pub notes: RefCell<super::notes::NoteSession>,
    pub note_syncing: Cell<bool>,
    pub note_save_timer: Timer,
    pub journal: RefCell<super::journal::JournalSession>,
    pub journal_shortcut: Cell<super::journal::JournalShortcut>,
    pub journal_syncing: Cell<bool>,
    pub journal_save_timer: Timer,
    pub reminder_notifier: RefCell<fastnote_platform::WindowsNotifier>,
    pub reminder_timer: Timer,
    pub reminder_dispatch_pending: Cell<bool>,
    pub reminder_validate_pending: Cell<bool>,
    pub reminder_paused: Cell<bool>,
    pub reminder_pending_dispatch: RefCell<Option<DispatchResult>>,
    pub reminder_startup_pending: Cell<bool>,
    pub reminder_feed: RefCell<Vec<fastnote_core::ReminderFeedEntry>>,
    pub reminder_feed_open: Cell<bool>,
    pub reminder_feed_request: Cell<u64>,
    pub reminder_targets: RefCell<HashMap<String, ReminderOwner>>,
    pub reminder_ui: RefCell<super::reminder_ui::ReminderUi>,
    /// ARCH-06 §8：进程存续期间持有单实例守卫；退出时释放锁并删除自己的锁文件。
    pub instance: RefCell<Option<InstanceGuard>>,
    /// 主窗正在关闭时收到的唤醒请求；关闭流程结束后再显示主窗口。
    pub pending_wake: RefCell<Option<Option<String>>>,
}

impl Runtime {
    pub(super) fn new(
        options: crate::startup::Startup,
        instance: Option<InstanceGuard>,
        started: std::time::Instant,
    ) -> Result<Rc<Self>, Box<dyn std::error::Error>> {
        let hidden = options.hidden;
        let restored = options.restored;
        let controller = AppController::new(SystemClock);
        let wake = make_wakeup();
        let worker = DbWorker::spawn_desktop(wake.clone(), restored)?;
        let (native_tx, native_rx) = bounded(256);
        install_event_handlers(native_tx.clone(), wake.clone());
        // 第二实例的唤醒与原生入口事件走同一条有界通道，不新增 UI 线程回调。
        let instance = instance.map(|mut guard| {
            let dispatch_tx = native_tx.clone();
            let dispatch_wake = wake.clone();
            guard.on_message(move |message| {
                let InstanceMessage::Show { route } = message;
                match dispatch_tx.try_send(NativeEvent::InstanceShow { route }) {
                    Ok(()) => dispatch_wake(),
                    Err(TrySendError::Full(_)) => {
                        tracing::warn!("instance wake queue full, newest request dropped")
                    }
                    Err(TrySendError::Disconnected(_)) => {}
                }
            });
            guard
        });
        let theme_monitor = WindowsThemeMonitor::new(native_tx, wake.clone())
            .map_err(|error| {
                tracing::warn!(
                    phase = "system_theme_monitor",
                    native_code = error.native_code(),
                    "theme listener unavailable, checking theme on window events instead"
                );
            })
            .ok();
        let runtime = Rc::new(Self {
            ui: RefCell::new(None),
            ui_epoch: Cell::new(UiEpoch::default()),
            ui_lease: RefCell::new(UiLease::default()),
            hot_lease_timer: Timer::default(),
            retained_feedback: RefCell::new(None),
            main_native: Cell::new(None),
            ui_hidden_at: Cell::new(None),
            pending_effects: RefCell::new(PendingEffects::default()),
            desktop_feedback: RefCell::new(DesktopFeedback::default()),
            ball: FloatingBall::new()?,
            menu: BallMenuWindow::new()?,
            controller: RefCell::new(controller),
            settings: RefCell::new(DesktopSettings::default()),
            settings_session: RefCell::new(super::settings::SettingsSession::default()),
            about_update: RefCell::new(super::about_update::DemoUpdate::default()),
            about_check_timer: Timer::default(),
            about_download_timer: Timer::default(),
            data: RefCell::new(super::data::DataSession::after_startup(options.residuals)),
            disk_space: Cell::new(None),
            theme: RefCell::new(ThemeState::default()),
            theme_monitor: RefCell::new(theme_monitor),
            worker,
            native: native_rx,
            tray: RefCell::new(None),
            hotkeys: RefCell::new(super::settings::hotkeys::GlobalHotkeys::default()),
            entry: Cell::new(None),
            autostart_available: Cell::new(false),
            autostart_checked: Cell::new(false),
            ready: Cell::new(false),
            initialized: Cell::new(false),
            hidden_start: hidden,
            restored_notice: Cell::new(restored),
            imported_notice: Cell::new(options.imported),
            started,
            presentation: Cell::new(Presentation::Hidden),
            busy: Cell::new(false),
            closing: Cell::new(false),
            finished: Cell::new(false),
            force_allowed: Cell::new(false),
            preference_repair: Cell::new(false),
            save_failed: Cell::new(false),
            geometry: Cell::new(None),
            restore: Cell::new(None),
            ball_position: RefCell::new(None),
            geometry_timer: Timer::default(),
            ball_idle_timer: Timer::default(),
            ball_fade_timer: Timer::default(),
            ball_fading_out: Cell::new(false),
            main_icon: Cell::new(0),
            main_caption: Cell::new(0),
            main_frame: Cell::new(None),
            menu_open: Cell::new(false),
            ball_native_pending: Cell::new(false),
            menu_native_pending: Cell::new(false),
            drag: RefCell::new(None),
            next_id: Cell::new(1),
            pending: RefCell::new(HashMap::new()),
            board: RefCell::new(super::board::BoardSession::default()),
            tasks: RefCell::new(TaskSession::new()),
            calendar: RefCell::new(super::calendar::CalendarSession::default()),
            capture: RefCell::new(None),
            focus_task_when_today: Cell::new(false),
            today_dirty: Cell::new(true),
            detail_dirty: Cell::new(true),
            task_day_timer: Timer::default(),
            task_clock: RefCell::new(ClockTracker::default()),
            task_syncing: Cell::new(false),
            notes: RefCell::new(super::notes::NoteSession::default()),
            note_syncing: Cell::new(false),
            note_save_timer: Timer::default(),
            journal: RefCell::new(super::journal::JournalSession::default()),
            journal_shortcut: Cell::new(super::journal::JournalShortcut::default()),
            journal_syncing: Cell::new(false),
            journal_save_timer: Timer::default(),
            reminder_notifier: RefCell::new(fastnote_platform::WindowsNotifier::new_with_wake(
                wake,
            )),
            reminder_timer: Timer::default(),
            reminder_dispatch_pending: Cell::new(false),
            reminder_validate_pending: Cell::new(false),
            reminder_paused: Cell::new(false),
            reminder_pending_dispatch: RefCell::new(None),
            reminder_startup_pending: Cell::new(true),
            reminder_feed: RefCell::new(Vec::new()),
            reminder_feed_open: Cell::new(false),
            reminder_feed_request: Cell::new(0),
            reminder_targets: RefCell::new(HashMap::new()),
            reminder_ui: RefCell::new(super::reminder_ui::ReminderUi::default()),
            instance: RefCell::new(instance),
            pending_wake: RefCell::new(None),
        });
        register(&runtime);
        runtime.connect_kernel();
        runtime.start_kernel_tasks();
        runtime.start_reminder_scheduler();
        runtime.refresh_system_theme();
        // DATA-02 §6：恢复启动先重建提醒基线；Loaded 成功后才显示主窗及恢复提示。
        if !hidden && !restored {
            runtime.ensure_ui()?;
        }
        tracing::info!(
            phase = "kernel_initialized",
            ui_present = runtime.with_ui(|_| ()).is_some(),
            "application kernel assembled"
        );
        Ok(runtime)
    }

    /// 临时访问主窗会话，不向内核泄漏组件所有权；缺失时不自动建窗。
    pub(super) fn with_ui<R>(&self, f: impl FnOnce(&UiSession) -> R) -> Option<R> {
        with_session(&self.ui, f)
    }

    pub(super) fn wakeup(self: &Rc<Self>) {
        self.check_ui_lease();
        while let Some(reply) = self.worker.try_reply() {
            let written = matches!(
                &reply,
                Reply::Saved { result: Ok(_), .. }
                    | Reply::SettingsSaved { result: Ok(_), .. }
                    | Reply::Executed { result: Ok(_), .. }
                    | Reply::NoteExecuted { result: Ok(_), .. }
                    | Reply::JournalExecuted { result: Ok(_), .. }
                    | Reply::Board { result: Ok(_), .. }
                    | Reply::Board {
                        result: Err(fastnote_store::board::BoardError::Committed { .. }),
                        ..
                    }
            );
            if written {
                self.invalidate_data();
            }
            match reply {
                Reply::DataRead { id, result } => self.data_snapshot_read(id, result),
                Reply::DataStarted { id, kind, cancel } => self.data_started(id, kind, cancel),
                Reply::DataProgress { id, progress } => self.data_progressed(id, progress),
                Reply::DataDone {
                    id,
                    kind,
                    result,
                    notify,
                    residuals,
                } => self.data_finished(id, kind, result, notify, residuals),
                Reply::DiskSpace(available) => self.apply_disk_warning(available),
                Reply::DataCleanup(paths) => self.data_cleanup_failed(paths),
                Reply::Board { id, result } => self.board_reply(id, result),
                Reply::Loaded(result) => self.loaded(result.map(|settings| *settings)),
                Reply::DataRecovered { imported } => {
                    self.restored_notice.set(true);
                    self.imported_notice.set(imported);
                }
                Reply::Saved { id, result } => self.saved(id, result),
                Reply::SettingsSaved { id, result } => self.setting_saved(id, result),
                Reply::SettingSuperseded { id } => self.setting_superseded(id),
                Reply::Executed { id, result } => {
                    if self.is_reminder_command(id) {
                        self.reminder_command_reply(result);
                    } else {
                        if let Ok(result) = &result {
                            if result.events.iter().any(|event| {
                                matches!(event, fastnote_core::AppEvent::RemindersChanged { .. })
                            }) {
                                self.schedule_reminder_wakeup();
                            }
                        }
                        self.task_executed(id, result)
                    }
                }
                Reply::Queried { id, result } => match self.reminder_query_target(id) {
                    Some(true) => self.reminder_for_reply(result),
                    Some(false) => self.reminder_label_reply(result),
                    None if id == self.reminder_feed_request.get() && id != 0 => self
                        .reminder_feed_reply(
                            result.unwrap_or(QueryResult::ReminderFeed(Vec::new())),
                        ),
                    None => match result {
                        Ok(QueryResult::ReminderFeed(entries)) => {
                            self.reminder_feed.borrow_mut().clone_from(&entries);
                        }
                        other => self.task_queried(id, other),
                    },
                },
                Reply::NoteExecuted { id, result } => self.note_executed(id, result),
                Reply::NoteQueried { id, result } => self.note_queried(id, result),
                Reply::JournalExecuted { id, result } => self.journal_executed(id, result),
                Reply::JournalQueried { id, result } => self.journal_queried(id, result),
                Reply::ReminderDispatched { result, .. } => self.reminder_dispatched(result),
                Reply::ReminderValidated { result, .. } => self.reminder_validated(result),
                Reply::ReminderSettled { result, .. } => {
                    if let Err(error) = result {
                        crate::reminders::diagnose(None, "reminder_settle", &error);
                    }
                }
                Reply::ReminderNextDue { result, .. } => self.reminder_next_due_reply(result),
                Reply::ReminderResynced { result, .. } => match result {
                    Ok(count) if count > 0 => {
                        tracing::info!(rescheduled = count, "reminder cursors rebuilt");
                        self.schedule_reminder_wakeup();
                    }
                    Ok(_) => {}
                    Err(error) => crate::reminders::diagnose(None, "reminder_resync", &error),
                },
            }
            self.flush_data_discard();
            if self.finished.get() {
                break;
            }
        }
        while let Ok(event) = self.native.try_recv() {
            if self.finished.get() {
                break;
            }
            self.native_action(event);
        }
        self.poll_notification_click();
        self.sync_minimized_timers();
        self.check_ui_lease();
    }

    pub(super) fn set_busy(&self, value: bool) {
        self.busy.set(value);
        self.emit_ui(UiEffect::SetBusy(value));
        self.sync_setting_view();
        self.sync_task_editor();
        self.paint_data();
    }

    pub(super) fn sync_settings(&self) {
        let (entry_mode, close_behavior) = {
            let settings = self.settings.borrow();
            (settings.entry_mode, settings.close_behavior)
        };
        let _ = self.with_ui(|ui| {
            ui.shell
                .component()
                .set_entry_mode(entry_mode.as_str().into());
            ui.shell
                .component()
                .set_close_behavior(close_behavior.as_str().into());
            ui.shell
                .component()
                .set_week_start(self.settings.borrow().week_start.as_str().into());
        });
        self.sync_setting_preview();
        self.sync_setting_view();
        self.sync_notification_status();
        self.sync_autostart();
        self.sync_task_editor();
    }

    pub(super) fn notice(&self, kind: ToastKind, message: impl Into<String>) {
        self.emit_ui(UiEffect::Toast(ToastRequest {
            kind,
            message: message.into(),
            action: None,
        }));
    }

    pub(super) fn queue(
        &self,
        changes: Vec<DesktopSetting>,
        completion: Completion,
        checkpoint: bool,
    ) -> bool {
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        if self.worker.save(id, changes.clone(), checkpoint).is_err() {
            self.notice(ToastKind::Error, "保存队列不可用，请稍后重试。");
            return false;
        }
        self.pending.borrow_mut().insert(
            id,
            PendingWrite {
                changes,
                completion,
            },
        );
        true
    }
}
