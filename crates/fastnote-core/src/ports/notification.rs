//! 系统通知平台端口；core 不依赖 OS 或 Slint。

use crate::{NotificationOutcome, NotificationRequest, NotificationStatus};

/// 探测权限、按需请求授权、提交即时通知并回传点击目标。
///
/// 平台调用不得在 DB 事务中执行。实现应幂等：重复请求权限不能反复弹系统框。
pub trait NotificationPort {
    /// 只读探测当前系统事实。
    fn status(&self) -> NotificationStatus;
    /// 首次主动确认规则时调用；拒绝后不反复弹框。
    fn request_permission(&mut self) -> NotificationStatus;
    /// 提交即时通知；系统接收不代表用户已看到。
    fn submit(&mut self, request: &NotificationRequest) -> NotificationOutcome;
    /// 取出最近一次点击回传的账本 ID；不支持点击时返回 None。
    fn poll_activation(&mut self) -> Option<String>;
}
