use fastnote_ui::{BannerKind, BannerRequest};

use crate::desktop::runtime::Runtime;

impl Runtime {
    pub(in crate::desktop) fn apply_disk_warning(&self, available: Option<u64>) {
        self.disk_space.set(available);
        if let Some(available) = available.filter(|value| *value <= 200_000_000) {
            tracing::warn!(
                phase = "disk_space_warning",
                available_bytes = available,
                "data partition is running low on space"
            );
        }
        self.restore_disk_warning();
    }

    pub(in crate::desktop) fn restore_disk_warning(&self) {
        let Some(available) = self.disk_space.get().filter(|value| *value <= 200_000_000) else {
            return;
        };
        let kind = if available <= 50_000_000 {
            BannerKind::Error
        } else {
            BannerKind::Warning
        };
        let request = BannerRequest::new(
            kind,
            format!(
                "磁盘空间不足，修改可能无法保存（数据分区剩余 {}）。",
                fastnote_ui::data_size(Some(available))
            ),
        )
        .with_action("查看存储位置", "navigate:设置?section=storage");
        let _ = self.with_ui(|ui| ui.shell.show_banner(request));
    }
}
