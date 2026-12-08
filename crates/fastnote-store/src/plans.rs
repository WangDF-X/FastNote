//! 计划板原型的计划读写，复用工作线程的 SQLite 连接。

use fastnote_core::{DateTime, NaiveDate, PlanId, Utc};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use thiserror::Error;

use crate::{SqliteSettings, StoreError};

/// 计划列表及编辑所需的数据。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanRecord {
    /// 计划 ID。
    pub id: PlanId,
    /// 计划名称。
    pub name: String,
    /// 可选纯文本描述。
    pub description: String,
    /// 可选开始日期。
    pub start_date: Option<NaiveDate>,
    /// 可选目标结束日期。
    pub end_date: Option<NaiveDate>,
    /// 是否已归档。
    pub archived: bool,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
    /// 最近更新时间。
    pub updated_at: DateTime<Utc>,
}

/// 计划操作的领域或存储错误。
#[derive(Debug, Error)]
pub enum PlanStoreError {
    /// 计划输入不满足约束。
    #[error("Invalid plan")]
    Invalid,
    /// 计划不存在。
    #[error("Plan not found")]
    NotFound,
    /// 归档计划不能编辑。
    #[error("Plan is archived")]
    Archived,
    /// 删除前须先归档。
    #[error("Plan must be archived")]
    NotArchived,
    /// 数据库操作失败；内部诊断不直接显示给用户。
    #[error("Plan storage error")]
    Storage(#[from] StoreError),
}

impl From<rusqlite::Error> for PlanStoreError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Storage(value.into())
    }
}

fn validate(
    name: &str,
    description: &str,
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
) -> Result<(), PlanStoreError> {
    if name.trim().is_empty()
        || name.trim().chars().count() > 100
        || description.chars().count() > 2000
        || matches!((start, end), (Some(a), Some(b)) if a > b)
    {
        return Err(PlanStoreError::Invalid);
    }
    Ok(())
}

impl SqliteSettings {
    /// 新建进行中计划；时间与 ID 由调用方提供。
    pub fn create_plan(
        &mut self,
        id: PlanId,
        name: &str,
        description: &str,
        start: Option<NaiveDate>,
        end: Option<NaiveDate>,
        now: DateTime<Utc>,
    ) -> Result<(), PlanStoreError> {
        validate(name, description, start, end)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::database::check_write_version(&tx)?;
        tx.execute(
            "INSERT INTO plans(id,name,description,start_date,target_end_date,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
            params![id.to_string(), name.trim(), description, start.map(|d| d.to_string()), end.map(|d| d.to_string()), now.to_rfc3339()],
        )?;
        crate::revision::bump(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// 更新未归档计划；不改变任务日期。
    pub fn update_plan(
        &mut self,
        id: PlanId,
        name: &str,
        description: &str,
        start: Option<NaiveDate>,
        end: Option<NaiveDate>,
        now: DateTime<Utc>,
    ) -> Result<(), PlanStoreError> {
        validate(name, description, start, end)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::database::check_write_version(&tx)?;
        let status: Option<String> = tx
            .query_row(
                "SELECT status FROM plans WHERE id=?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        match status.as_deref() {
            None => return Err(PlanStoreError::NotFound),
            Some("archived") => return Err(PlanStoreError::Archived),
            Some("active") => {}
            _ => return Err(PlanStoreError::Storage(StoreError::integrity())),
        }
        tx.execute("UPDATE plans SET name=?2,description=?3,start_date=?4,target_end_date=?5,updated_at=?6 WHERE id=?1", params![id.to_string(), name.trim(), description, start.map(|d| d.to_string()), end.map(|d| d.to_string()), now.to_rfc3339()])?;
        crate::revision::bump(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// 将计划归档或恢复；归档不会更改任务内容。
    ///
    /// 归档时返回同一事务内被暂停的 active 提醒数量，供 UI 提示影响范围。
    pub fn set_plan_archived(
        &mut self,
        id: PlanId,
        archived: bool,
        now: DateTime<Utc>,
    ) -> Result<usize, PlanStoreError> {
        let stamp = now.to_rfc3339();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::database::check_write_version(&tx)?;
        let count = tx.execute(
            "UPDATE plans SET status=?2,archived_at=?3,updated_at=?4 WHERE id=?1",
            params![
                id.to_string(),
                if archived { "archived" } else { "active" },
                if archived { Some(&stamp) } else { None },
                &stamp
            ],
        )?;
        if count == 0 {
            return Err(PlanStoreError::NotFound);
        }
        if archived {
            let paused = tx.execute("UPDATE reminders SET state='paused',next_fire_at=NULL,revision=revision+1,updated_at=?2 WHERE state='active' AND task_id IN (SELECT id FROM tasks WHERE plan_id=?1)", params![id.to_string(), stamp])?;
            crate::revision::bump(&tx)?;
            tx.commit()?;
            return Ok(paused);
        }
        crate::revision::bump(&tx)?;
        tx.commit()?;
        Ok(0)
    }

    /// 永久删除已归档计划及其任务；调用者必须先取得用户确认。
    pub fn delete_archived_plan(&mut self, id: PlanId) -> Result<(), PlanStoreError> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::database::check_write_version(&tx)?;
        let status: Option<String> = tx
            .query_row(
                "SELECT status FROM plans WHERE id=?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        match status.as_deref() {
            None => return Err(PlanStoreError::NotFound),
            Some("active") => return Err(PlanStoreError::NotArchived),
            Some("archived") => {}
            _ => return Err(PlanStoreError::Storage(StoreError::integrity())),
        }
        tx.execute("DELETE FROM app_settings WHERE key IN (SELECT 'spike.board.expanded.' || id FROM tasks WHERE plan_id=?1)",[id.to_string()])?;
        tx.execute("DELETE FROM plans WHERE id=?1", [id.to_string()])?;
        crate::revision::bump(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// 查询计划；进行中按更新时间、归档按归档时间倒序。
    pub fn list_plans(&self, archived: bool) -> Result<Vec<PlanRecord>, PlanStoreError> {
        let mut stmt = self.connection.prepare("SELECT id,name,description,start_date,target_end_date,status,created_at,updated_at FROM plans WHERE status=?1 ORDER BY CASE WHEN status='archived' THEN archived_at ELSE updated_at END DESC,id DESC")?;
        let rows = stmt.query_map([if archived { "archived" } else { "active" }], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        let mut plans = Vec::new();
        for row in rows {
            let (id, name, description, start, end, status, created, updated) = row?;
            let parse_date = |value: Option<String>| {
                value
                    .map(|s| {
                        NaiveDate::parse_from_str(&s, "%Y-%m-%d")
                            .map_err(|_| StoreError::integrity())
                    })
                    .transpose()
            };
            plans.push(PlanRecord {
                id: id.parse().map_err(|_| StoreError::integrity())?,
                name,
                description,
                start_date: parse_date(start)?,
                end_date: parse_date(end)?,
                archived: status == "archived",
                created_at: created.parse().map_err(|_| StoreError::integrity())?,
                updated_at: updated.parse().map_err(|_| StoreError::integrity())?,
            });
        }
        Ok(plans)
    }
}
