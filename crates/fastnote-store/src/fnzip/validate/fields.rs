use std::collections::{HashMap, HashSet};

use fastnote_core::{ImageMediaType, Priority, TaskKind, TaskStatus};

use crate::data::{DataError, DataTaskControl};

use super::super::{format, invalid};

fn task(record: &format::Task) -> Result<(), DataError> {
    let date = |value: &Option<String>| value.as_deref().map(super::date).transpose();
    let time = |value: &Option<String>| {
        value
            .as_deref()
            .map(|time| {
                fastnote_core::parse_task_time(time)
                    .map_err(|_| invalid())?
                    .ok_or_else(invalid)
            })
            .transpose()
    };
    let timestamp = |value: &Option<String>| value.as_deref().map(super::timestamp).transpose();
    let task = fastnote_core::Task {
        id: record.id.parse().map_err(|_| invalid())?,
        plan_id: record
            .plan_id
            .as_deref()
            .map(|id| id.parse().map_err(|_| invalid()))
            .transpose()?,
        parent_id: record
            .parent_id
            .as_deref()
            .map(|id| id.parse().map_err(|_| invalid()))
            .transpose()?,
        kind: match record.kind.as_str() {
            "task" => TaskKind::Task,
            "stage" => TaskKind::Stage,
            _ => return Err(invalid()),
        },
        title: record.title.clone(),
        description: record.description.clone(),
        status: record
            .status
            .as_deref()
            .map(|value| TaskStatus::parse(value).ok_or_else(invalid))
            .transpose()?,
        priority: Priority::parse(record.priority).ok_or_else(invalid)?,
        start_date: date(&record.start_date)?,
        start_time: time(&record.start_time)?,
        due_date: date(&record.due_date)?,
        due_time: time(&record.due_time)?,
        completed_at: timestamp(&record.completed_at)?,
        status_changed_at: super::timestamp(&record.status_changed_at)?,
        sort_order: record.sort_order,
        created_at: super::timestamp(&record.created_at)?,
        updated_at: super::timestamp(&record.updated_at)?,
    };
    task.validate().map_err(|_| invalid())?;
    if task.title.trim() != task.title {
        return Err(invalid());
    }
    super::times(&record.created_at, &record.updated_at)?;
    super::timestamp(&record.status_changed_at)?;
    Ok(())
}

pub(super) fn check(
    bundle: &format::Bundle,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    for record in &bundle.plans {
        control.check()?;
        let check = || {
            let start = record.start_date.as_deref().map(super::date).transpose()?;
            let end = record
                .target_end_date
                .as_deref()
                .map(super::date)
                .transpose()?;
            if record.name.trim() != record.name
                || record.name.is_empty()
                || record.name.chars().count() > 100
                || record.description.chars().count() > 2000
                || matches!((start, end), (Some(start), Some(end)) if start > end)
                || !matches!(record.status.as_str(), "active" | "archived")
                || (record.status == "archived") != record.archived_at.is_some()
            {
                return Err(invalid());
            }
            if let Some(at) = &record.archived_at {
                super::timestamp(at)?;
            }
            super::times(&record.created_at, &record.updated_at)
        };
        check().map_err(|error| error.at("计划", &record.id))?;
    }
    for record in &bundle.tasks {
        control.check()?;
        task(record).map_err(|error| error.at("任务", &record.id))?;
    }
    let task_index: HashMap<_, _> = bundle
        .tasks
        .iter()
        .map(|task| (task.id.as_str(), task))
        .collect();
    let mut converted = HashSet::new();
    for record in &bundle.manifest.notes {
        control.check()?;
        super::times(&record.created_at, &record.updated_at)
            .map_err(|error| error.at("小记", &record.id))?;
        if let Some(id) = &record.converted_task_id {
            if !converted.insert(id)
                || !task_index
                    .get(id.as_str())
                    .is_some_and(|task| task.kind == "task")
            {
                return Err(invalid().at("小记", &record.id));
            }
        }
    }
    let mut dates = HashSet::new();
    for record in &bundle.manifest.journals {
        control.check()?;
        super::date(&record.entry_date).map_err(|error| error.at("日记", &record.id))?;
        super::times(&record.created_at, &record.updated_at)
            .map_err(|error| error.at("日记", &record.id))?;
        if !dates.insert(record.entry_date.as_str()) {
            return Err(invalid().at("日记", &record.id));
        }
    }
    let mut per_day = HashMap::<&str, u32>::new();
    let mut positions = HashSet::new();
    for record in &bundle.manifest.attachments {
        control.check()?;
        let count = per_day.entry(&record.entry_date).or_default();
        *count = count.checked_add(1).ok_or_else(invalid)?;
        if !dates.contains(record.entry_date.as_str())
            || *count > fastnote_core::MAX_JOURNAL_ATTACHMENTS
            || !positions.insert((&record.entry_date, record.position))
            || ImageMediaType::parse(&record.media_type).is_none()
            || record.byte_size == 0
            || record.byte_size as usize > fastnote_core::MAX_JOURNAL_ATTACHMENT_BYTES
            || record.width == 0
            || record.height == 0
            || u64::from(record.width)
                .checked_mul(u64::from(record.height))
                .is_none_or(|pixels| pixels > fastnote_core::MAX_JOURNAL_ATTACHMENT_PIXELS)
        {
            return Err(invalid().at("日记图片", &record.id));
        }
        super::timestamp(&record.created_at).map_err(|error| error.at("日记图片", &record.id))?;
    }
    Ok(())
}
