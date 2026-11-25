use std::collections::HashSet;

use fastnote_core::data::DataCounts;
use fastnote_core::{DateTime, NaiveDate, Utc};

use crate::data::{DataError, DataTaskControl};

use super::{format::Bundle, invalid};

mod fields;
mod reminders;
mod trees;

pub(super) fn timestamp(value: &str) -> Result<DateTime<Utc>, DataError> {
    let parsed = DateTime::parse_from_rfc3339(value).map_err(|_| invalid())?;
    if parsed.offset().local_minus_utc() != 0 {
        return Err(invalid());
    }
    Ok(parsed.with_timezone(&Utc))
}

pub(super) fn date(value: &str) -> Result<NaiveDate, DataError> {
    fastnote_core::parse_task_date(value)
        .map_err(|_| invalid())?
        .ok_or_else(invalid)
}

pub(super) fn id(value: &str) -> Result<(), DataError> {
    let id: fastnote_core::TaskId = value.parse().map_err(|_| invalid())?;
    if id.to_string() != value {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn times(created: &str, updated: &str) -> Result<(), DataError> {
    if timestamp(updated)? < timestamp(created)? {
        Err(invalid())
    } else {
        Ok(())
    }
}

pub(super) fn capacity(counts: &DataCounts) -> Result<(), DataError> {
    if counts.plans > 1000
        || counts.tasks > 100_000
        || counts.task_dependencies > 50_000
        || counts.notes > 100_000
        || counts.journals > 50_000
        || counts.note_folders > super::limits::ENTRIES
    {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn bundle(bundle: &Bundle, control: &mut DataTaskControl) -> Result<(), DataError> {
    let manifest = &bundle.manifest;
    capacity(&manifest.counts)?;
    if manifest.format_version != super::format::VERSION
        || manifest.fastnote_version.is_empty()
        || manifest.fastnote_version.len() > 64
        || !manifest
            .fastnote_version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+'))
    {
        return Err(invalid());
    }
    timestamp(&manifest.exported_at)?;
    let actual = DataCounts {
        plans: bundle.plans.len() as u64,
        tasks: bundle.tasks.len() as u64,
        task_dependencies: bundle.dependencies.len() as u64,
        note_folders: manifest.note_folders.len() as u64,
        notes: manifest.notes.len() as u64,
        journals: manifest.journals.len() as u64,
        journal_attachments: manifest.attachments.len() as u64,
        reminders: bundle.reminders.rules.len() as u64,
        reminder_deliveries: bundle.reminders.deliveries.len() as u64,
    };
    if actual != manifest.counts {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    for (entity, values) in [
        (
            "计划",
            bundle
                .plans
                .iter()
                .map(|record| record.id.as_str())
                .collect::<Vec<_>>(),
        ),
        (
            "任务",
            bundle
                .tasks
                .iter()
                .map(|record| record.id.as_str())
                .collect(),
        ),
        (
            "小记目录",
            manifest
                .note_folders
                .iter()
                .map(|record| record.id.as_str())
                .collect(),
        ),
        (
            "小记",
            manifest
                .notes
                .iter()
                .map(|record| record.id.as_str())
                .collect(),
        ),
        (
            "日记",
            manifest
                .journals
                .iter()
                .map(|record| record.id.as_str())
                .collect(),
        ),
        (
            "日记图片",
            manifest
                .attachments
                .iter()
                .map(|record| record.id.as_str())
                .collect(),
        ),
        (
            "提醒",
            bundle
                .reminders
                .rules
                .iter()
                .map(|record| record.id.as_str())
                .collect(),
        ),
        (
            "提醒历史",
            bundle
                .reminders
                .deliveries
                .iter()
                .map(|record| record.id.as_str())
                .collect(),
        ),
    ] {
        for value in values {
            control.check()?;
            id(value).map_err(|error| error.at(entity, value))?;
            if !ids.insert(value) {
                return Err(invalid().at(entity, value));
            }
        }
    }
    fields::check(bundle, control)?;
    trees::tasks(bundle, control)?;
    super::mapping::validate(manifest, control)?;
    reminders::check(bundle, control)?;
    super::settings::validate(&bundle.settings)
}
