//! 首个公开交换格式 v1 的冻结 DTO；不把数据库 Schema 或第三方 ZIP 类型外露。

use fastnote_core::data::{DataCounts, TransferInfo};
use serde::{Deserialize, Serialize};

use crate::data::{DataError, DataErrorCode, DataTaskControl};

use super::archive::FnzipArchiveReader;
use super::{invalid, limits};

mod counts;

pub(super) const VERSION: u32 = 1;
pub(super) const JSON_PATHS: [&str; 6] = [
    "manifest.json",
    "data/plans.json",
    "data/tasks.json",
    "data/dependencies.json",
    "data/reminders.json",
    "data/settings.json",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub format_version: u32,
    pub fastnote_version: String,
    pub exported_at: String,
    #[serde(with = "counts")]
    pub counts: DataCounts,
    pub note_folders: Vec<Folder>,
    pub notes: Vec<Note>,
    pub journals: Vec<Journal>,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub id: String,
    pub name: String,
    pub description: String,
    pub start_date: Option<String>,
    pub target_end_date: Option<String>,
    pub status: String,
    pub sort_order: i64,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Task {
    pub id: String,
    pub plan_id: Option<String>,
    pub parent_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub status: Option<String>,
    pub priority: i32,
    pub start_date: Option<String>,
    pub start_time: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub completed_at: Option<String>,
    pub status_changed_at: String,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dependency {
    pub task_id: String,
    pub depends_on_task_id: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Folder {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub path: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Note {
    pub id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub path: String,
    pub converted_task_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Journal {
    pub id: String,
    pub entry_date: String,
    pub path: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attachment {
    pub id: String,
    pub entry_date: String,
    pub position: u32,
    pub path: String,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub byte_size: u32,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reminder {
    pub id: String,
    pub task_id: Option<String>,
    pub note_id: Option<String>,
    pub schedule_kind: String,
    pub local_date: Option<String>,
    pub local_time: String,
    pub weekday: Option<u32>,
    pub next_fire_at: Option<String>,
    pub last_handled_at: Option<String>,
    pub state: String,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delivery {
    pub id: String,
    pub reminder_id: String,
    pub rule_revision: i64,
    pub scheduled_for: String,
    pub outcome: String,
    pub handled_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reminders {
    pub rules: Vec<Reminder>,
    pub deliveries: Vec<Delivery>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Setting {
    pub key: String,
    pub value: String,
    pub updated_at: String,
}

#[derive(Clone, Debug)]
pub(super) struct Bundle {
    pub manifest: Manifest,
    pub plans: Vec<Plan>,
    pub tasks: Vec<Task>,
    pub dependencies: Vec<Dependency>,
    pub reminders: Reminders,
    pub settings: Vec<Setting>,
}

impl Bundle {
    pub fn info(
        &self,
        path: std::path::PathBuf,
        entries: u64,
        uncompressed_bytes: u64,
        archive_bytes: Option<u64>,
    ) -> Result<TransferInfo, DataError> {
        Ok(TransferInfo {
            path,
            format_version: self.manifest.format_version,
            app_version: self.manifest.fastnote_version.clone(),
            exported_at: super::validate::timestamp(&self.manifest.exported_at)?,
            counts: self.manifest.counts.clone(),
            entries,
            uncompressed_bytes,
            archive_bytes,
            ignored_settings: self
                .settings
                .iter()
                .filter(|setting| !super::settings::portable(&setting.key))
                .count() as u64,
        })
    }
}

fn json<T: serde::de::DeserializeOwned>(
    archive: &FnzipArchiveReader,
    path: &str,
    budget: &mut limits::Budget,
    control: &mut DataTaskControl,
) -> Result<T, DataError> {
    let bytes = archive.read(path, budget, control)?;
    serde_json::from_slice(&bytes).map_err(|error| {
        DataError::source(
            DataErrorCode::ImportValidation,
            std::io::Error::other(error),
        )
    })
}

pub(super) fn read(
    archive: &FnzipArchiveReader,
    control: &mut DataTaskControl,
) -> Result<(Bundle, limits::Budget), DataError> {
    let mut budget = limits::Budget::default();
    let bytes = archive.read("manifest.json", &mut budget, control)?;
    #[derive(Deserialize)]
    struct Envelope {
        format_version: u32,
    }
    let version: Envelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if version.format_version != VERSION {
        return Err(DataError::new(DataErrorCode::ImportVersion));
    }
    let manifest = serde_json::from_slice(&bytes).map_err(|error| {
        DataError::source(
            DataErrorCode::ImportValidation,
            std::io::Error::other(error),
        )
    })?;
    drop(bytes);
    let bundle = Bundle {
        manifest,
        plans: json(archive, "data/plans.json", &mut budget, control)?,
        tasks: json(archive, "data/tasks.json", &mut budget, control)?,
        dependencies: json(archive, "data/dependencies.json", &mut budget, control)?,
        reminders: json(archive, "data/reminders.json", &mut budget, control)?,
        settings: json(archive, "data/settings.json", &mut budget, control)?,
    };
    Ok((bundle, budget))
}
