use fastnote_ui::{BackupRowView, DataView};
use slint::{ModelRc, VecModel};

use crate::desktop::runtime::Runtime;

impl Runtime {
    pub(in crate::desktop) fn paint_data(&self) {
        let session = self.data.borrow();
        let error = |key| session.errors.get(key).cloned().unwrap_or_default().into();
        let mut view = DataView {
            ready: session.snapshot.is_some(),
            inventory_ready: session.inventory.is_some(),
            loading: session.reading.is_some(),
            load_error: error("load"),
            directory_error: error("directory"),
            database_error: error("database"),
            operation_error: error("operation"),
            last_result: session.last_result.clone().into(),
            last_error: session.last_error.clone().into(),
            has_result_file: session.last_file.is_some(),
            ..Default::default()
        };
        if let Some(snapshot) = &session.snapshot {
            let usage = &snapshot.usage;
            view.directory = usage.directory.to_string_lossy().into_owned().into();
            view.database = usage.database.to_string_lossy().into_owned().into();
            view.database_size = fastnote_ui::data_size(usage.database_bytes).into();
            view.image_size = format!(
                "{} 张 · {}",
                usage
                    .image_count
                    .map(|count| count.to_string())
                    .unwrap_or_else(|| "统计失败".to_owned()),
                fastnote_ui::data_size(usage.image_bytes)
            )
            .into();
            view.text_size = fastnote_ui::data_size(usage.text_bytes).into();
            view.other_size = fastnote_ui::data_size(usage.other_bytes).into();
            view.available_size = fastnote_ui::data_size(usage.available_bytes).into();
            view.disk_level = fastnote_ui::disk_space_level(usage.available_bytes);
            view.database_level = fastnote_ui::database_size_level(usage.database_bytes);
        }
        view.manual_directory = self
            .current_manual_directory()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into();
        view.manual_error = session
            .errors
            .get("manual-directory")
            .cloned()
            .unwrap_or_default()
            .into();
        let mut rows = Vec::new();
        if let Some(inventory) = &session.inventory {
            view.manual_directory = inventory.directory.to_string_lossy().into_owned().into();
            if let Some(error) = inventory.directory_error {
                view.manual_error = fastnote_ui::data_error_message(error).into();
            }
            if let Some(managed) = &inventory.managed {
                view.has_managed = true;
                if let Some(info) = &managed.info {
                    view.managed_valid = true;
                    let created_label = info
                        .created_at
                        .with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M:%S")
                        .to_string();
                    view.managed_detail = fastnote_ui::managed_backup_detail(info, &created_label);
                    view.managed_summary =
                        format!("{}\n{}", created_label, fastnote_ui::backup_summary(info)).into();
                } else if let Some(error) = managed.error {
                    view.managed_summary = fastnote_ui::data_error_message(error).into();
                }
            }
            let total = inventory.manual.len();
            view.manual_count = format!("共 {} 份 · 每页 20 份", total).into();
            view.previous = session.backup_page > 0;
            view.next = (session.backup_page + 1) * 20 < total;
            for (index, entry) in inventory
                .manual
                .iter()
                .enumerate()
                .skip(session.backup_page * 20)
                .take(20)
            {
                let detail = entry
                    .info
                    .as_ref()
                    .map(|info| {
                        format!(
                            "{} · {}",
                            info.created_at
                                .with_timezone(&chrono::Local)
                                .format("%Y-%m-%d %H:%M:%S"),
                            fastnote_ui::data_size(Some(info.bytes))
                        )
                    })
                    .unwrap_or_default();
                rows.push(BackupRowView {
                    index: index as i32,
                    name: entry
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                        .into(),
                    path: entry.path.to_string_lossy().into_owned().into(),
                    detail: detail.into(),
                    error: entry
                        .error
                        .map(fastnote_ui::data_error_message)
                        .unwrap_or_default()
                        .into(),
                    valid: entry.info.is_some(),
                });
            }
        }
        view.has_prepared = session.prepared.is_some();
        if let Some((_, info)) = &session.prepared {
            view.prepared_summary = format!(
                "{}\n{}\n完整性检查通过",
                info.path.display(),
                fastnote_ui::backup_summary(info)
            )
            .into();
        }
        if let Some(preview) = &session.transfer {
            view.has_import_preview = preview.importing;
            view.has_export_preview = !preview.importing;
            view.preview_path = preview.info.path.to_string_lossy().into_owned().into();
            view.preview_summary = fastnote_ui::transfer_summary(&preview.info).into();
        }
        let task = session.task();
        let active = task.is_some() || session.restart_failed || session.reopen_failed;
        let title = if session.reopen_failed {
            "数据库暂不可重新打开".to_owned()
        } else if session.restart_failed {
            "自动重启未完成".to_owned()
        } else {
            task.map(|task| task.kind.label().to_owned())
                .unwrap_or_default()
        };
        let detail = if session.reopen_failed {
            format!("为避免继续写入，本进程已停止访问数据库。原数据的安全备份和回滚文件已保留，请退出后重新打开 FastNote。\n{}", session.last_error)
        } else if session.restart_failed {
            format!(
                "数据替换已完成。请退出并手动重新打开 FastNote，本进程不再修改数据。\n{}",
                session.last_error
            )
        } else {
            task.map(|task| {
                if task.cancel_requested && task.cancelable() {
                    "正在请求取消，清理未提交文件…".to_owned()
                } else {
                    format!(
                        "{}{}",
                        fastnote_ui::data_phase_label(task.progress.phase),
                        if task.progress.total > 0 {
                            format!(" · {} / {}", task.progress.completed, task.progress.total)
                        } else {
                            String::new()
                        }
                    )
                }
            })
            .unwrap_or_default()
        };
        let percent = task.map_or(100, |task| i32::from(task.progress.percent));
        let cancelable = task.is_some_and(|task| task.cancelable() && !task.cancel_requested);
        let blocked = session.blocks();
        let busy = session.busy();
        let restart = session.restart_failed || session.reopen_failed;
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_data_view(view);
            window.set_backup_rows(ModelRc::new(VecModel::from(rows)));
            window.set_data_busy(busy);
            window.set_data_task_active(active);
            window.set_data_blocking(blocked);
            window.set_data_task_title(title.into());
            window.set_data_task_detail(detail.into());
            window.set_data_task_percent(percent);
            window.set_data_task_cancelable(cancelable);
            window.set_data_restart_required(restart);
        });
    }
}
