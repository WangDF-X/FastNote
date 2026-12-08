use chrono::NaiveDate;

use crate::derive::calendar::DayAgenda;
use crate::{
    NotificationStatus, Reminder, ReminderFeedEntry, ReminderOwner, TaskDetail, TaskId, TodayView,
};

/// 今日和共享详情查询；各组加载上限是会话展示状态，不持久化。
#[derive(Clone, Copy, Debug)]
pub enum Query {
    /// 每组初始 200，最多 1000。
    Today { date: NaiveDate, limits: [u32; 4] },
    /// 查询闭区间内每日的日历安排；最多 62 天。
    Calendar { start: NaiveDate, end: NaiveDate },
    /// 全局复用的任务详情。
    TaskDetail(TaskId),
    /// 单个任务或小记的提醒规则。
    ReminderFor { owner: ReminderOwner },
    /// 应用内到时/错过列表，按时刻倒序。
    ReminderFeed,
    /// 系统通知能力/授权状态。
    NotificationStatus,
}

/// 查询结果只包含 core 定义的读模型。
#[derive(Clone, Debug)]
pub enum QueryResult {
    /// 今日视图。
    Today(TodayView),
    /// 按日期升序返回每日安排。
    Calendar(Vec<(NaiveDate, DayAgenda)>),
    /// 任务详情。
    TaskDetail(Box<TaskDetail>),
    /// 提醒规则；未设置为 None。
    Reminder(Option<Reminder>),
    /// 提醒投递列表。
    ReminderFeed(Vec<ReminderFeedEntry>),
    /// 系统通知能力/授权状态。
    NotificationStatus(NotificationStatus),
}
