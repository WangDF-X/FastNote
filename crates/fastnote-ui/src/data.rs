//! DATA-01/02/03：固定中文文案与容量、备份及交换摘要，不访问文件系统或存储错误源。

use fastnote_core::data::{
    BackupInfo, BackupKind, DataCounts, DataErrorCode, DataPhase, TransferInfo,
};
use slint::{ModelRc, VecModel};

use crate::{BackupCountView, ManagedBackupDetail};

/// 数据错误的安全中文映射，不将用户路径/SQL/原始错误交给 Toast 或日志。
pub fn data_error_message(code: DataErrorCode) -> &'static str {
    match code {
        DataErrorCode::Canceled => "操作已取消，当前数据未改变。",
        DataErrorCode::Busy => "已有数据任务运行，请完成或取消后重试。",
        DataErrorCode::PathInvalid => "该位置不可用，仅支持本机固定盘、U 盘或移动硬盘；不支持同步盘、网络共享或无法确认的路径。",
        DataErrorCode::Full => "磁盘剩余空间不足，无法创建备份或临时文件。",
        DataErrorCode::BackupInvalid => "这不是有效的 FastNote 备份文件。",
        DataErrorCode::BackupVersion => "备份由更高版本创建，请先升级 FastNote。",
        DataErrorCode::BackupCorrupt => "备份文件或元数据已损坏，无法恢复。",
        DataErrorCode::BackupFailed => "备份操作失败，请检查磁盘空间、目录权限或外部盘连接后重试。",
        DataErrorCode::RestoreFailed => "恢复未完成，原数据与安全备份已保留，请重试。",
        DataErrorCode::ImportFormat => "文件格式不正确，请选择 FastNote 导出的数据包。",
        DataErrorCode::ImportVersion => "交换格式版本不兼容，请升级 FastNote。",
        DataErrorCode::ImportValidation => "文件内容校验未通过。",
        DataErrorCode::ImportTooLarge => "数据包超过安全上限，无法导入。",
        DataErrorCode::ImportFailed => "导入失败，当前数据未改变。",
        DataErrorCode::ExportTooLarge => "当前数据超过导出安全上限，请清理后重试。",
        DataErrorCode::ExportFailed => "导出失败，请重试。",
    }
}

/// 容量使用十进制单位，与磁盘剩余容量的 200/50 MB 阈值一致。
pub fn data_size(bytes: Option<u64>) -> String {
    match bytes {
        None => "统计失败，请刷新重试".to_owned(),
        Some(value) if value < 1000 => format!("{value} B"),
        Some(value) if value < 1_000_000 => format!("{:.1} KB", value as f64 / 1000.0),
        Some(value) if value < 1_000_000_000 => format!("{:.1} MB", value as f64 / 1_000_000.0),
        Some(value) => format!("{:.2} GB", value as f64 / 1_000_000_000.0),
    }
}

/// 磁盘剩余容量等级：0 正常/未知、1 不超过 200 MB、2 不超过 50 MB。
pub fn disk_space_level(bytes: Option<u64>) -> i32 {
    match bytes {
        Some(bytes) if bytes <= 50_000_000 => 2,
        Some(bytes) if bytes <= 200_000_000 => 1,
        _ => 0,
    }
}

/// 数据库物理体积等级：0 正常/未知、1 达到 200 MB、2 达到 500 MB。
pub fn database_size_level(bytes: Option<u64>) -> i32 {
    match bytes {
        Some(bytes) if bytes >= 500_000_000 => 2,
        Some(bytes) if bytes >= 200_000_000 => 1,
        _ => 0,
    }
}

/// 备份创建原因的中文标签。
pub fn backup_kind_label(kind: BackupKind) -> &'static str {
    match kind {
        BackupKind::Routine => "常规自动备份",
        BackupKind::PreMigration => "迁移前安全备份",
        BackupKind::PreRestore => "恢复前安全备份",
        BackupKind::PreImport => "导入前安全备份",
        BackupKind::Manual => "手动备份",
    }
}

/// 不含正文的完整数量摘要。
pub fn data_counts_label(counts: &DataCounts) -> String {
    format!(
        "计划 {} · 任务/阶段 {} · 小记 {} · 日记 {} · 图片 {} · 提醒 {}",
        counts.plans,
        counts.tasks,
        counts.notes,
        counts.journals,
        counts.journal_attachments,
        counts.reminders
    )
}

/// 版本、大小及集合摘要；时间的本地化由应用时钟负责。
pub fn backup_summary(info: &BackupInfo) -> String {
    format!(
        "{} · FastNote {} · Schema {} · {}\n{}",
        backup_kind_label(info.kind),
        info.app_version,
        info.schema_version,
        data_size(Some(info.bytes)),
        data_counts_label(&info.counts)
    )
}

/// 已核验备份的结构化展示；`created_label` 由应用层按原本地时区规则生成。
///
/// 不解析旧摘要字符串，也不读取文件；数量保留为完整十进制字符串，避免窄化溢出。
pub fn managed_backup_detail(info: &BackupInfo, created_label: &str) -> ManagedBackupDetail {
    let counts = [
        ("计划", info.counts.plans),
        ("任务与阶段", info.counts.tasks),
        ("小记", info.counts.notes),
        ("日记", info.counts.journals),
        ("图片", info.counts.journal_attachments),
        ("提醒", info.counts.reminders),
    ]
    .into_iter()
    .map(|(label, value)| BackupCountView {
        label: label.into(),
        value: value.to_string().into(),
    })
    .collect::<Vec<_>>();
    ManagedBackupDetail {
        kind: backup_kind_label(info.kind).into(),
        created_label: created_label.into(),
        size: data_size(Some(info.bytes)).into(),
        app_version: info.app_version.clone().into(),
        schema_version: info.schema_version.to_string().into(),
        counts: ModelRc::new(VecModel::from(counts)),
    }
}

/// 数据任务当前阶段。
pub fn data_phase_label(phase: DataPhase) -> &'static str {
    match phase {
        DataPhase::Preparing => "准备",
        DataPhase::Reading => "读取",
        DataPhase::Writing => "写入",
        DataPhase::Checking => "校验",
        DataPhase::Committing => "提交（不可取消）",
        DataPhase::Complete => "完成",
    }
}

/// DATA-03：只展示已验证的版本、数量、容量及被忽略设置数，不包含正文。
pub fn transfer_summary(info: &TransferInfo) -> String {
    let archive_size = info
        .archive_bytes
        .map(|bytes| data_size(Some(bytes)))
        .unwrap_or_else(|| "导出完成后确定".to_owned());
    format!(
        "格式 v{} · FastNote {}\n导出时间：{}\n{}\n依赖 {} · 小记目录 {} · 提醒历史 {}\n预计写入（未压缩数据）：{} · {} 个归档条目\n归档大小：{}\n忽略非可移植/未知设置：{} 项",
        info.format_version,
        info.app_version,
        info.exported_at.format("%Y-%m-%d %H:%M:%S UTC"),
        data_counts_label(&info.counts),
        info.counts.task_dependencies,
        info.counts.note_folders,
        info.counts.reminder_deliveries,
        data_size(Some(info.uncompressed_bytes)),
        info.entries,
        archive_size,
        info.ignored_settings,
    )
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    #[test]
    fn test_managed_backup_detail_keeps_local_label_versions_and_named_counts() {
        let info = BackupInfo {
            path: "fake-backup.fnsbackup".into(),
            created_at: fastnote_core::DateTime::parse_from_rfc3339("2026-11-25T00:00:15Z")
                .unwrap()
                .with_timezone(&fastnote_core::Utc),
            app_version: "0.1.0".to_owned(),
            schema_version: 6,
            data_revision: 1,
            kind: BackupKind::Routine,
            bytes: 7_700_000,
            counts: DataCounts {
                plans: 2,
                tasks: 17,
                notes: 6,
                journals: 2,
                journal_attachments: 1,
                ..Default::default()
            },
        };
        let detail = managed_backup_detail(&info, "2026-11-25 08:00:15");
        assert_eq!(detail.kind.as_str(), "常规自动备份");
        assert_eq!(detail.created_label.as_str(), "2026-11-25 08:00:15");
        assert_eq!(detail.size.as_str(), "7.7 MB");
        assert_eq!(detail.app_version.as_str(), "0.1.0");
        assert_eq!(detail.schema_version.as_str(), "6");
        assert_eq!(detail.counts.row_count(), 6);
        for (index, (label, value)) in [
            ("计划", "2"),
            ("任务与阶段", "17"),
            ("小记", "6"),
            ("日记", "2"),
            ("图片", "1"),
            ("提醒", "0"),
        ]
        .into_iter()
        .enumerate()
        {
            let count = detail.counts.row_data(index).unwrap();
            assert_eq!(count.label.as_str(), label);
            assert_eq!(count.value.as_str(), value);
        }
    }

    #[test]
    fn test_managed_backup_detail_preserves_large_counts_and_safety_backup_kind() {
        let info = BackupInfo {
            path: "fake-safety.fnsbackup".into(),
            created_at: fastnote_core::DateTime::parse_from_rfc3339("2026-11-25T00:00:15Z")
                .unwrap()
                .with_timezone(&fastnote_core::Utc),
            app_version: "0.1.0".to_owned(),
            schema_version: 6,
            data_revision: 1,
            kind: BackupKind::PreImport,
            bytes: 0,
            counts: DataCounts {
                tasks: u64::MAX,
                ..Default::default()
            },
        };
        let detail = managed_backup_detail(&info, "local-time-label");
        assert_eq!(detail.kind.as_str(), "导入前安全备份");
        assert_eq!(detail.size.as_str(), "0 B");
        assert_eq!(
            detail.counts.row_data(1).unwrap().value.as_str(),
            u64::MAX.to_string()
        );
        assert_eq!(detail.counts.row_data(0).unwrap().value.as_str(), "0");
    }

    #[test]
    fn test_sizes_distinguish_absent_from_zero_and_do_not_hide_failed_statistics() {
        assert_eq!(data_size(Some(0)), "0 B");
        assert_eq!(data_size(Some(200_000_000)), "200.0 MB");
        assert!(data_size(None).contains("统计失败"));
        assert!(data_error_message(DataErrorCode::PathInvalid).contains("同步盘"));
    }

    #[test]
    fn test_remaining_disk_and_database_size_use_independent_thresholds() {
        assert_eq!(disk_space_level(None), 0);
        assert_eq!(disk_space_level(Some(0)), 2);
        assert_eq!(disk_space_level(Some(50_000_000)), 2);
        assert_eq!(disk_space_level(Some(50_000_001)), 1);
        assert_eq!(disk_space_level(Some(200_000_000)), 1);
        assert_eq!(disk_space_level(Some(200_000_001)), 0);
        assert_eq!(database_size_level(None), 0);
        assert_eq!(database_size_level(Some(199_999_999)), 0);
        assert_eq!(database_size_level(Some(200_000_000)), 1);
        assert_eq!(database_size_level(Some(499_999_999)), 1);
        assert_eq!(database_size_level(Some(500_000_000)), 2);
        assert_eq!(database_size_level(Some(u64::MAX)), 2);
    }

    #[test]
    fn test_storage_backup_and_full_transfer_pages_are_live_without_fake_placeholders() {
        let main = include_str!("../ui/app-window.slint");
        assert!(main.contains("if root.settings-section == \"storage\": StoragePage {"));
        assert!(main.contains("if root.settings-section == \"backup\": BackupPage {"));
        assert!(main.contains("rows: root.backup-rows; busy: root.data-busy;"));
        assert!(main.contains("if root.settings-section == \"import-export\": TransferPage {"));
        assert!(!main.contains("完整 .fnzip 导入导出尚未接入"));
        assert!(!main.contains("内存门禁待评审"));
        let storage = include_str!("../ui/data/storage.slint");
        for label in [
            "数据目录",
            "数据库文件",
            "数据库总大小",
            "图片",
            "文本",
            "其他",
            "磁盘剩余空间",
        ] {
            assert!(storage.contains(label));
        }
        assert!(!storage.contains("更改目录") && !storage.contains("迁移备份"));
        let path = include_str!("../ui/data/path-row.slint");
        assert!(path.contains("read-only: true; single-line: true;"));
        assert!(path.contains("font-family: \"Consolas\""));
    }

    #[test]
    fn test_data_progress_is_instantiated_globally_with_cancel_details_exit_and_bounded_text() {
        let main = include_str!("../ui/app-window.slint");
        assert_eq!(main.matches("DataProgressHost {").count(), 1);
        for binding in [
            "active: root.data-task-active; blocking: root.data-blocking;",
            "cancelable: root.data-task-cancelable; restart-required: root.data-restart-required;",
            "canceled => { root.route_action(\"data:cancel\"); }",
            "details => { root.route_action(\"data:details\"); }",
            "exited => { root.route_action(\"desktop:quit\"); }",
        ] {
            assert!(main.contains(binding));
        }
        let progress = include_str!("../ui/data/progress.slint");
        assert!(progress.contains("if root.blocking: TouchArea"));
        assert!(progress.contains("height: min(160px, detail-text.preferred-height);"));
        assert!(progress.contains("enabled: root.cancelable || root.restart-required;"));
        let dialog = include_str!("../ui/components/dialog-host.slint");
        assert!(dialog.contains("ScrollView"));
    }

    #[test]
    fn test_transfer_page_exposes_real_actions_preview_discard_and_safe_local_boundaries() {
        let page = include_str!("../ui/data/transfer.slint");
        for action in [
            "data:choose-export",
            "data:choose-import",
            "data:import-prepared",
            "data:export-prepared",
            "data:discard-transfer",
            "data:open-result",
        ] {
            assert!(page.contains(action));
        }
        for text in [
            "未加密",
            "完整替换",
            "不提供追加或合并",
            "设备设置",
            "阻断式进度",
            "同步盘",
        ] {
            assert!(page.contains(text));
        }
        assert!(page.contains("!root.busy"));
        // SET-01 §3.6：常驻摘要配色由卡片承担，普通说明由共享提示组件承担。
        assert!(page.contains("SettingCard {"));
        assert!(include_str!("../ui/settings/card.slint")
            .contains("color: ShellPalette.text-secondary;"));
        assert!(page.contains("ReadonlyPath"));
        assert!(!page.contains("密码") && !page.contains("上传"));
    }
}
