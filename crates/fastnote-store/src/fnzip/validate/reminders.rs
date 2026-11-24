use std::collections::{HashMap, HashSet};

use crate::data::{DataError, DataTaskControl};

use super::super::{format::Bundle, invalid};

pub(super) fn check(bundle: &Bundle, control: &mut DataTaskControl) -> Result<(), DataError> {
    let tasks: HashMap<_, _> = bundle
        .tasks
        .iter()
        .map(|task| (task.id.as_str(), task))
        .collect();
    let notes: HashSet<_> = bundle
        .manifest
        .notes
        .iter()
        .map(|note| note.id.as_str())
        .collect();
    let plans: HashMap<_, _> = bundle
        .plans
        .iter()
        .map(|plan| (plan.id.as_str(), plan))
        .collect();
    let mut owners = HashSet::new();
    for reminder in &bundle.reminders.rules {
        control.check()?;
        let check = || {
            if reminder.revision < 1
                || !matches!(reminder.state.as_str(), "active" | "paused" | "finished")
                || (reminder.state == "active") != reminder.next_fire_at.is_some()
            {
                return Err(invalid());
            }
            fastnote_core::parse_task_time(&reminder.local_time)
                .map_err(|_| invalid())?
                .ok_or_else(invalid)?;
            match reminder.schedule_kind.as_str() {
                "once" if reminder.weekday.is_none() => {
                    super::date(reminder.local_date.as_deref().ok_or_else(invalid)?)?;
                }
                "daily" if reminder.local_date.is_none() && reminder.weekday.is_none() => {}
                "weekly"
                    if reminder.local_date.is_none()
                        && reminder.weekday.is_some_and(|day| (1..=7).contains(&day)) => {}
                _ => return Err(invalid()),
            }
            match (&reminder.task_id, &reminder.note_id) {
                (Some(task), None) => {
                    let task = tasks.get(task.as_str()).ok_or_else(invalid)?;
                    if task.kind != "task"
                        || (reminder.state == "active"
                            && (task.status.as_deref() == Some("done")
                                || task
                                    .plan_id
                                    .as_deref()
                                    .and_then(|id| plans.get(id))
                                    .is_some_and(|plan| plan.status == "archived")))
                    {
                        return Err(invalid());
                    }
                }
                (None, Some(note)) if notes.contains(note.as_str()) => {}
                _ => return Err(invalid()),
            }
            if let Some(value) = &reminder.next_fire_at {
                super::timestamp(value)?;
            }
            if let Some(value) = &reminder.last_handled_at {
                super::timestamp(value)?;
            }
            super::times(&reminder.created_at, &reminder.updated_at)
        };
        check().map_err(|error| error.at("提醒", &reminder.id))?;
        let owner = reminder
            .task_id
            .as_deref()
            .or(reminder.note_id.as_deref())
            .ok_or_else(invalid)?;
        if !owners.insert(owner) {
            return Err(invalid().at("提醒", &reminder.id));
        }
    }
    let reminders: HashSet<_> = bundle
        .reminders
        .rules
        .iter()
        .map(|reminder| reminder.id.as_str())
        .collect();
    let mut deliveries = HashSet::new();
    for delivery in &bundle.reminders.deliveries {
        control.check()?;
        let at = super::timestamp(&delivery.scheduled_for)?;
        super::timestamp(&delivery.handled_at)?;
        if !reminders.contains(delivery.reminder_id.as_str())
            || delivery.rule_revision < 1
            || !matches!(
                delivery.outcome.as_str(),
                "claimed" | "submitted" | "failed" | "missed" | "suppressed"
            )
            || !deliveries.insert((&delivery.reminder_id, delivery.rule_revision, at))
        {
            return Err(invalid().at("提醒历史", &delivery.id));
        }
    }
    Ok(())
}
