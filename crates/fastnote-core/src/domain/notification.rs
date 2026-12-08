//! REM-01 §3.2/§4.2：系统通知能力、请求和结果。
//!
//! 权限状态是系统事实，不写入 `app_settings`；平台适配器负责实现
//! [`NotificationPort`](crate::NotificationPort)。

use crate::ReminderOwner;
use thiserror::Error;

/// 系统通知授权/能力状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationState {
    /// 尚未探测或尚未请求。
    Unknown,
    /// 系统允许提交。
    Authorized,
    /// 用户或系统策略拒绝。
    Denied,
    /// 通知服务缺失或平台不支持。
    Unavailable,
}

/// 一次状态探测结果；`reason` 只放可读短原因，不含用户内容。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationStatus {
    /// 当前状态。
    pub state: NotificationState,
    /// 可读原因（例如“系统通知服务不可用”）。
    pub reason: Option<String>,
    /// 点击后是否能把目标 ID 回传给应用。
    pub clickable: bool,
}

impl NotificationStatus {
    /// 构造只有状态的结果。
    pub fn new(state: NotificationState) -> Self {
        Self {
            state,
            reason: None,
            clickable: state == NotificationState::Authorized,
        }
    }

    /// 是否允许提交。
    pub fn authorized(&self) -> bool {
        self.state == NotificationState::Authorized
    }
}

/// 通知正文类型；默认不携带任务标题或小记正文。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationKind {
    /// 「有一项任务需要查看，点击打开」。
    Task,
    /// 「有一条小记需要查看，点击打开」。
    Note,
    /// 同一批次超过 3 项时汇总「有 N 项」。
    Summary {
        /// 不同 owner 数量。
        count: u32,
    },
}

/// 平台提交请求；`id` 只用于应用内定位，不开放任意 URI/命令。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationRequest {
    /// 账本 ID 或汇总批次 ID。
    pub id: String,
    /// 正文类型。
    pub kind: NotificationKind,
    /// 单条通知的目标；汇总通知为空。
    pub target: Option<ReminderOwner>,
}

/// 平台提交结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationOutcome {
    /// 操作系统已接受。
    Submitted,
    /// 权限拒绝。
    Denied,
    /// 服务缺失/平台不支持。
    Unavailable,
    /// 即时提交失败。
    Failed,
}

/// 稳定的通知错误码；UI 按码映射中文，不依赖平台原始错误。
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum NotificationErrorCode {
    /// 授权拒绝。
    #[error("E_NOTIFICATION_DENIED")]
    Denied,
    /// 系统服务缺失。
    #[error("E_NOTIFICATION_UNAVAILABLE")]
    Unavailable,
    /// 即时提交失败或遗留 claimed 不确定。
    #[error("E_NOTIFICATION_FAILED")]
    Failed,
}

impl NotificationOutcome {
    /// 是否视为系统已送达。
    pub fn submitted(self) -> bool {
        self == Self::Submitted
    }

    /// 失败时返回稳定错误码；`Submitted` 返回 None。
    pub fn error_code(self) -> Option<NotificationErrorCode> {
        match self {
            Self::Submitted => None,
            Self::Denied => Some(NotificationErrorCode::Denied),
            Self::Unavailable => Some(NotificationErrorCode::Unavailable),
            Self::Failed => Some(NotificationErrorCode::Failed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_notification_outcome_exposes_stable_error_codes() {
        assert_eq!(NotificationOutcome::Submitted.error_code(), None);
        assert_eq!(
            NotificationOutcome::Denied.error_code(),
            Some(NotificationErrorCode::Denied)
        );
        assert_eq!(
            NotificationOutcome::Unavailable.error_code(),
            Some(NotificationErrorCode::Unavailable)
        );
        assert_eq!(
            NotificationOutcome::Failed.error_code(),
            Some(NotificationErrorCode::Failed)
        );
        assert_eq!(
            NotificationErrorCode::Denied.to_string(),
            "E_NOTIFICATION_DENIED"
        );
        assert_eq!(
            NotificationErrorCode::Unavailable.to_string(),
            "E_NOTIFICATION_UNAVAILABLE"
        );
        assert_eq!(
            NotificationErrorCode::Failed.to_string(),
            "E_NOTIFICATION_FAILED"
        );
    }
}
