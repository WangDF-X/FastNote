//! SET-03：关于页更新区的视图模型与本地演示状态。
//!
//! 真实更新服务尚未接入：这里只维护界面需要展示的状态和演示数据。
//! 后续接入时把 `DemoUpdate` 替换为真实服务，保持 `AboutUpdateView` 与动作名不变即可。

use fastnote_ui::AboutUpdateView;
use slint::{ModelRc, SharedString, VecModel};

const DEMO_VERSION: &str = "0.2.0";
const DEMO_RELEASE_DATE: &str = "2026-12-04";
const DEMO_RELEASE_SIZE: &str = "4.8 MB";
const DEMO_NOTES: [&str; 2] = [
    "新增全局快捷键唤出与任务置顶功能",
    "优化 SQLite 本地索引，冷启动速度提升 35%",
];

/// 与 Slint `AboutUpdateView.state` 一一对应。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Unwired,
    Latest,
    Available,
    Checking,
    Failed,
}

impl Phase {
    fn state(self) -> i32 {
        match self {
            Self::Unwired => 0,
            Self::Latest => 1,
            Self::Available => 2,
            Self::Checking => 3,
            Self::Failed => 4,
        }
    }
}

/// 当前更新区的演示状态；真实服务接入后由同一组方法返回真实结果。
pub(super) struct DemoUpdate {
    phase: Phase,
    progress: i32,
    download_ready: bool,
    next_after_check: Phase,
}

impl Default for DemoUpdate {
    fn default() -> Self {
        Self {
            // 发布通道尚未接入前先用演示数据呈现完整排版。
            phase: Phase::Latest,
            progress: 0,
            download_ready: false,
            next_after_check: Phase::Available,
        }
    }
}

impl DemoUpdate {
    pub(super) fn is_download_ready(&self) -> bool {
        self.download_ready
    }

    pub(super) fn view(&self) -> AboutUpdateView {
        let (status, summary): (String, &str) = match self.phase {
            Phase::Unwired => ("待接入".to_owned(), "自动更新检查服务尚未接入"),
            Phase::Latest => (
                "已是最新".to_owned(),
                "上次检查：刚刚 · 点击版本号可复制环境信息",
            ),
            Phase::Available => (
                format!("发现 v{DEMO_VERSION}"),
                "有可用的新版本，建议更新以获得最新优化",
            ),
            Phase::Checking => ("检查中".to_owned(), "正在连接更新服务器获取版本信息…"),
            Phase::Failed => (
                "检查失败".to_owned(),
                "无法连接到更新服务器，请检查网络连接后重试",
            ),
        };
        let (progress_label, download_label) = if self.download_ready {
            (
                format!("下载完成，准备安装 v{DEMO_VERSION}"),
                "重启并安装更新".to_owned(),
            )
        } else if self.progress > 0 {
            (
                format!("正在下载 FastNote-{DEMO_VERSION}-x64.msi…"),
                "正在下载…".to_owned(),
            )
        } else {
            (String::new(), "立即下载更新".to_owned())
        };
        AboutUpdateView {
            state: self.phase.state(),
            status_label: status.into(),
            summary: summary.into(),
            latest_version: DEMO_VERSION.into(),
            release_date: DEMO_RELEASE_DATE.into(),
            release_size: DEMO_RELEASE_SIZE.into(),
            notes: ModelRc::new(VecModel::from(
                DEMO_NOTES
                    .iter()
                    .map(|note| SharedString::from(*note))
                    .collect::<Vec<_>>(),
            )),
            progress: self.progress,
            progress_label: progress_label.into(),
            download_label: download_label.into(),
            download_ready: self.download_ready,
            banner_open: self.phase == Phase::Available,
        }
    }

    pub(super) fn start_check(&mut self) -> bool {
        if self.phase == Phase::Checking || self.phase == Phase::Unwired {
            return false;
        }
        // 演示状态依次轮换「发现新版本 → 检查失败 → 已是最新」，便于确认四种视觉状态；
        // 接入真实服务后这里改为服务返回结果。
        self.next_after_check = match self.phase {
            Phase::Latest => Phase::Available,
            Phase::Available => Phase::Failed,
            Phase::Failed => Phase::Latest,
            _ => Phase::Available,
        };
        self.phase = Phase::Checking;
        self.progress = 0;
        self.download_ready = false;
        true
    }

    pub(super) fn finish_check(&mut self) -> Phase {
        if self.phase == Phase::Checking {
            self.phase = self.next_after_check;
        }
        self.phase
    }

    pub(super) fn start_download(&mut self) -> bool {
        if self.phase != Phase::Available || self.download_ready {
            return false;
        }
        if self.progress == 0 {
            self.progress = 4;
        }
        true
    }

    /// 返回 true 表示本次下载已到 100%，调用方应停止计时器。
    pub(super) fn tick_download(&mut self) -> bool {
        if self.phase != Phase::Available || self.progress <= 0 || self.download_ready {
            return false;
        }
        self.progress = (self.progress + 17).min(100);
        if self.progress >= 100 {
            self.download_ready = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn test_demo_update_cycles_through_the_four_visible_states() {
        let mut update = DemoUpdate::default();
        assert_eq!(update.phase, Phase::Latest);
        assert!(update.start_check());
        assert_eq!(update.phase, Phase::Checking);
        assert_eq!(update.finish_check(), Phase::Available);
        assert!(update.start_check());
        assert_eq!(update.finish_check(), Phase::Failed);
        assert!(update.start_check());
        assert_eq!(update.finish_check(), Phase::Latest);
    }

    #[test]
    fn test_unwired_and_checking_states_cannot_restart_a_check() {
        let mut update = DemoUpdate {
            phase: Phase::Unwired,
            ..DemoUpdate::default()
        };
        assert!(!update.start_check());
        update.phase = Phase::Checking;
        assert!(!update.start_check());
    }

    #[test]
    fn test_download_progress_only_runs_for_available_release() {
        let mut update = DemoUpdate {
            phase: Phase::Available,
            ..DemoUpdate::default()
        };
        assert!(update.start_download());
        assert_eq!(update.progress, 4);
        let mut done = false;
        for _ in 0..16 {
            done = update.tick_download();
            if done {
                break;
            }
        }
        assert!(done);
        assert_eq!(update.progress, 100);
        assert!(update.is_download_ready());
        assert!(!update.start_download());
    }

    #[test]
    fn test_view_exposes_demo_release_and_hides_banner_while_checking() {
        let mut update = DemoUpdate {
            phase: Phase::Available,
            ..DemoUpdate::default()
        };
        let view = update.view();
        assert_eq!(view.state, 2);
        assert!(view.banner_open);
        assert_eq!(view.latest_version.as_str(), DEMO_VERSION);
        assert_eq!(view.notes.row_count(), DEMO_NOTES.len());
        assert_eq!(view.download_label.as_str(), "立即下载更新");

        update.phase = Phase::Checking;
        assert!(!update.view().banner_open);
    }
}
