use rusqlite::{params, Connection, TransactionBehavior};

use crate::data::{DataError, DataTaskControl};

use super::super::super::format::Bundle;

pub(super) fn entities(
    connection: &mut Connection,
    bundle: &Bundle,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch("PRAGMA defer_foreign_keys=ON;")?;
    for record in &bundle.plans {
        control.check()?;
        tx.execute("INSERT INTO plans(id,name,description,start_date,target_end_date,status,sort_order,archived_at,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)", params![record.id, record.name, record.description, record.start_date, record.target_end_date, record.status, record.sort_order, record.archived_at, record.created_at, record.updated_at])?;
    }
    for record in &bundle.tasks {
        control.check()?;
        tx.execute("INSERT INTO tasks(id,plan_id,parent_id,kind,title,description,status,priority,start_date,start_time,due_date,due_time,completed_at,status_changed_at,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)", params![record.id, record.plan_id, record.parent_id, record.kind, record.title, record.description, record.status, record.priority, record.start_date, record.start_time, record.due_date, record.due_time, record.completed_at, record.status_changed_at, record.sort_order, record.created_at, record.updated_at])?;
    }
    for record in &bundle.dependencies {
        control.check()?;
        tx.execute(
            "INSERT INTO task_dependencies(task_id,depends_on_task_id,created_at) VALUES(?1,?2,?3)",
            params![record.task_id, record.depends_on_task_id, record.created_at],
        )?;
    }
    for record in &bundle.manifest.note_folders {
        control.check()?;
        tx.execute("INSERT INTO note_folders(id,parent_id,name,created_at,updated_at) VALUES(?1,?2,?3,?4,?5)", params![record.id, record.parent_id, record.name, record.created_at, record.updated_at])?;
    }
    control.check()?;
    tx.commit()?;
    Ok(())
}

pub(super) fn reminders(
    connection: &mut Connection,
    bundle: &Bundle,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for record in &bundle.reminders.rules {
        control.check()?;
        tx.execute("INSERT INTO reminders(id,task_id,note_id,schedule_kind,local_date,local_time,weekday,next_fire_at,last_handled_at,state,revision,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)", params![record.id, record.task_id, record.note_id, record.schedule_kind, record.local_date, record.local_time, record.weekday, record.next_fire_at, record.last_handled_at, record.state, record.revision, record.created_at, record.updated_at])?;
    }
    for record in &bundle.reminders.deliveries {
        control.check()?;
        tx.execute("INSERT INTO reminder_deliveries(id,reminder_id,rule_revision,scheduled_for,outcome,handled_at) VALUES(?1,?2,?3,?4,?5,?6)", params![record.id, record.reminder_id, record.rule_revision, record.scheduled_for, record.outcome, record.handled_at])?;
    }
    control.check()?;
    tx.commit()?;
    Ok(())
}
