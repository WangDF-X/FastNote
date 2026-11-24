use rusqlite::Connection;

use crate::data::{DataError, DataTaskControl};

use super::super::format::{Delivery, Dependency, Plan, Reminder, Task};

pub(super) fn plans(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Plan>, DataError> {
    super::rows(connection, "SELECT id,name,description,start_date,target_end_date,status,sort_order,archived_at,created_at,updated_at FROM plans ORDER BY id", control, |row| Ok(Plan {
        id: row.get(0)?, name: row.get(1)?, description: row.get(2)?, start_date: row.get(3)?, target_end_date: row.get(4)?, status: row.get(5)?, sort_order: row.get(6)?, archived_at: row.get(7)?, created_at: row.get(8)?, updated_at: row.get(9)?,
    }))
}

pub(super) fn tasks(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Task>, DataError> {
    super::rows(connection, "SELECT id,plan_id,parent_id,kind,title,description,status,priority,start_date,start_time,due_date,due_time,completed_at,status_changed_at,sort_order,created_at,updated_at FROM tasks ORDER BY id", control, |row| Ok(Task {
        id: row.get(0)?, plan_id: row.get(1)?, parent_id: row.get(2)?, kind: row.get(3)?, title: row.get(4)?, description: row.get(5)?, status: row.get(6)?, priority: row.get(7)?, start_date: row.get(8)?, start_time: row.get(9)?, due_date: row.get(10)?, due_time: row.get(11)?, completed_at: row.get(12)?, status_changed_at: row.get(13)?, sort_order: row.get(14)?, created_at: row.get(15)?, updated_at: row.get(16)?,
    }))
}

pub(super) fn dependencies(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Dependency>, DataError> {
    super::rows(connection, "SELECT task_id,depends_on_task_id,created_at FROM task_dependencies ORDER BY task_id,depends_on_task_id", control, |row| Ok(Dependency { task_id: row.get(0)?, depends_on_task_id: row.get(1)?, created_at: row.get(2)? }))
}

pub(super) fn reminders(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Reminder>, DataError> {
    super::rows(connection, "SELECT id,task_id,note_id,schedule_kind,local_date,local_time,weekday,next_fire_at,last_handled_at,state,revision,created_at,updated_at FROM reminders ORDER BY id", control, |row| Ok(Reminder {
        id: row.get(0)?, task_id: row.get(1)?, note_id: row.get(2)?, schedule_kind: row.get(3)?, local_date: row.get(4)?, local_time: row.get(5)?, weekday: row.get(6)?, next_fire_at: row.get(7)?, last_handled_at: row.get(8)?, state: row.get(9)?, revision: row.get(10)?, created_at: row.get(11)?, updated_at: row.get(12)?,
    }))
}

pub(super) fn deliveries(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Delivery>, DataError> {
    super::rows(connection, "SELECT id,reminder_id,rule_revision,scheduled_for,outcome,handled_at FROM reminder_deliveries ORDER BY id", control, |row| Ok(Delivery { id: row.get(0)?, reminder_id: row.get(1)?, rule_revision: row.get(2)?, scheduled_for: row.get(3)?, outcome: row.get(4)?, handled_at: row.get(5)? }))
}
