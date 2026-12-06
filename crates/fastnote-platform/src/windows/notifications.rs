//! Windows 原生 Toast 适配（REM-01 §6）。
//!
//! 该实现尽力提交系统 Toast；未安装/未注册 AppUserModelID 时返回
//! `Unavailable`，由应用内列表降级。点击回传需要安装包注册激活身份，
//! 当前版本在无法回传时返回 `clickable=false`，但不慌报已读/已送达。

use std::sync::mpsc::{self, Receiver, Sender};

use fastnote_core::{
    NotificationKind, NotificationOutcome, NotificationPort, NotificationRequest,
    NotificationState, NotificationStatus,
};
use windows::core::{IInspectable, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

/// 未打包应用必须注册 AppUserModelID 才能提交 Toast。
///
/// 在 HKCU 下写入 DisplayName/IconUri；重复调用幂等，不写机器级注册表。
fn register_identity(application_id: &str) {
    let Ok(executable) = std::env::current_exe() else {
        return;
    };
    let subkey = wide(&format!(
        "Software\\Classes\\AppUserModelId\\{application_id}"
    ));
    let icon = wide(&executable.to_string_lossy());
    for (name, value) in [("DisplayName", wide("FastNote")), ("IconUri", icon)] {
        let name = wide(name);
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                windows::core::PCWSTR(subkey.as_ptr()),
                windows::core::PCWSTR(name.as_ptr()),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                u32::try_from(value.len() * 2).unwrap_or(u32::MAX),
            )
        };
        if result.0 != 0 {
            tracing::warn!(
                phase = "notification_identity",
                native_code = result.0,
                "AppUserModelID registration failed"
            );
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Windows Toast 适配器；只在 UI 线程调用。
pub struct WindowsNotifier {
    status: NotificationStatus,
    application_id: HSTRING,
    activation_tx: Sender<String>,
    activation_rx: Receiver<String>,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    /// 保持 Toast 对象存活，直到系统关闭或用户点击，确保 Activated 事件可回传。
    toasts: Vec<ToastNotification>,
}

impl Default for WindowsNotifier {
    fn default() -> Self {
        Self::new()
    }
}

/// 稳定的开发期 AppUserModelID；安装包可替换为 MSI 注册值。
const APP_ID: &str = "FastNote.Desktop";

impl WindowsNotifier {
    /// 使用稳定的开发期 AppUserModelID；安装包可替换为 MSI 注册值。
    pub fn new() -> Self {
        Self::new_with_wake(std::sync::Arc::new(|| {}))
    }

    /// 传入事件循环唤醒函数；点击 Toast 时从任意线程唤醒 UI。
    pub fn new_with_wake(wake: std::sync::Arc<dyn Fn() + Send + Sync>) -> Self {
        register_identity(APP_ID);
        let (activation_tx, activation_rx) = mpsc::channel();
        Self {
            status: NotificationStatus {
                state: NotificationState::Unknown,
                reason: None,
                clickable: true,
            },
            application_id: HSTRING::from(APP_ID),
            activation_tx,
            activation_rx,
            wake,
            toasts: Vec::new(),
        }
    }

    fn unavailable(&mut self, reason: &str) -> NotificationOutcome {
        self.status = NotificationStatus {
            state: NotificationState::Unavailable,
            reason: Some(reason.to_owned()),
            clickable: false,
        };
        NotificationOutcome::Unavailable
    }

    fn body(kind: NotificationKind) -> String {
        match kind {
            NotificationKind::Task => "有一项任务需要查看，点击打开".to_owned(),
            NotificationKind::Note => "有一条小记需要查看，点击打开".to_owned(),
            NotificationKind::Summary { count } => {
                format!("有 {count} 项错过的提醒，点击查看列表")
            }
        }
    }

    fn xml(request: &NotificationRequest) -> String {
        // 固定文案，不插入任务标题/小记正文；launch 只承载账本 ID。
        format!(
            "<toast launch=\"{}\"><visual><binding template=\"ToastGeneric\">\
             <text>FastNote 提醒</text><text>{}</text></binding></visual></toast>",
            request.id,
            Self::body(request.kind)
        )
    }
}

impl NotificationPort for WindowsNotifier {
    fn status(&self) -> NotificationStatus {
        self.status.clone()
    }

    fn request_permission(&mut self) -> NotificationStatus {
        register_identity(APP_ID);
        // Windows Toast 没有可编程授权弹框；用创建通知器探测服务/身份是否可用。
        self.status =
            match ToastNotificationManager::CreateToastNotifierWithId(&self.application_id) {
                Ok(_) => NotificationStatus {
                    state: NotificationState::Authorized,
                    reason: None,
                    clickable: true,
                },
                Err(error) => {
                    tracing::warn!(
                        phase = "notification_probe",
                        native_code = error.code().0,
                        "windows toast notifier unavailable"
                    );
                    NotificationStatus {
                        state: NotificationState::Unavailable,
                        reason: Some("系统通知不可用；安装版需注册 FastNote 通知身份。".to_owned()),
                        clickable: false,
                    }
                }
            };
        self.status.clone()
    }

    fn submit(&mut self, request: &NotificationRequest) -> NotificationOutcome {
        register_identity(APP_ID);
        let activation_tx = self.activation_tx.clone();
        let wake = self.wake.clone();
        let id = request.id.clone();
        let result = (|| -> windows::core::Result<ToastNotification> {
            let xml = XmlDocument::new()?;
            xml.LoadXml(&HSTRING::from(Self::xml(request)))?;
            let toast = ToastNotification::CreateToastNotification(&xml)?;
            let handler =
                TypedEventHandler::<ToastNotification, IInspectable>::new(move |_sender, _args| {
                    let _ = activation_tx.send(id.clone());
                    wake();
                    Ok(())
                });
            toast.Activated(&handler)?;
            let notifier =
                ToastNotificationManager::CreateToastNotifierWithId(&self.application_id)?;
            notifier.Show(&toast)?;
            Ok(toast)
        })();
        match result {
            Ok(toast) => {
                self.toasts.push(toast);
                if self.toasts.len() > 32 {
                    self.toasts.drain(0..self.toasts.len() - 32);
                }
                self.status = NotificationStatus {
                    state: NotificationState::Authorized,
                    reason: None,
                    clickable: true,
                };
                NotificationOutcome::Submitted
            }
            Err(error) => {
                let reason = "系统通知不可用，请在系统设置中允许 FastNote 通知";
                tracing::warn!(
                    phase = "notification_submit",
                    native_code = error.code().0,
                    "windows toast unavailable"
                );
                let _ = self.unavailable(reason);
                NotificationOutcome::Unavailable
            }
        }
    }

    fn poll_activation(&mut self) -> Option<String> {
        self.activation_rx.try_recv().ok()
    }
}
