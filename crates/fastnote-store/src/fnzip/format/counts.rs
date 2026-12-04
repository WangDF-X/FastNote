//! 交换格式数量字段单独冻结；不继承通用领域 DTO 接受未知字段的策略。

use fastnote_core::data::DataCounts;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Counts {
    plans: u64,
    tasks: u64,
    task_dependencies: u64,
    note_folders: u64,
    notes: u64,
    journals: u64,
    journal_attachments: u64,
    reminders: u64,
    reminder_deliveries: u64,
}

pub(super) fn serialize<S: Serializer>(
    value: &DataCounts,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    Counts {
        plans: value.plans,
        tasks: value.tasks,
        task_dependencies: value.task_dependencies,
        note_folders: value.note_folders,
        notes: value.notes,
        journals: value.journals,
        journal_attachments: value.journal_attachments,
        reminders: value.reminders,
        reminder_deliveries: value.reminder_deliveries,
    }
    .serialize(serializer)
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<DataCounts, D::Error> {
    let value = Counts::deserialize(deserializer)?;
    Ok(DataCounts {
        plans: value.plans,
        tasks: value.tasks,
        task_dependencies: value.task_dependencies,
        note_folders: value.note_folders,
        notes: value.notes,
        journals: value.journals,
        journal_attachments: value.journal_attachments,
        reminders: value.reminders,
        reminder_deliveries: value.reminder_deliveries,
    })
}
