use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, TryRecvError};
use fastnote_core::data::{DataPhase, DataProgress};

use super::{DataError, DataErrorCode};

/// 单个同步长任务的通道取消/进度边界，不共享可变业务状态。
pub struct DataTaskControl {
    cancel: Receiver<()>,
    report: Box<dyn FnMut(DataProgress) -> bool + Send>,
    committing: bool,
    canceled: bool,
    last: Option<DataProgress>,
    reported_at: Instant,
    residual_paths: Vec<PathBuf>,
}

impl DataTaskControl {
    /// 创建控制器；回调返回 false 表示 UI 接收端已关闭，应停止未提交工作。
    pub fn new(
        cancel: Receiver<()>,
        report: impl FnMut(DataProgress) -> bool + Send + 'static,
    ) -> Self {
        Self {
            cancel,
            report: Box::new(report),
            committing: false,
            canceled: false,
            last: None,
            reported_at: Instant::now(),
            residual_paths: Vec::new(),
        }
    }

    /// 测试或启动期无需交互的控制器。
    pub fn silent() -> Self {
        Self::new(crossbeam_channel::never(), |_| true)
    }

    /// 在每个 64 KiB 块/实体边界检测取消，提交阶段不响应取消。
    pub fn check(&mut self) -> Result<(), DataError> {
        if self.committing {
            return Ok(());
        }
        self.canceled |= !matches!(self.cancel.try_recv(), Err(TryRecvError::Empty));
        if self.canceled {
            Err(DataError::new(DataErrorCode::Canceled))
        } else {
            Ok(())
        }
    }

    /// 发布有界频率的真实阶段进度，避免占满结果通道。
    pub fn progress(
        &mut self,
        phase: DataPhase,
        percent: u8,
        completed: u64,
        total: u64,
    ) -> Result<(), DataError> {
        self.check()?;
        let progress = DataProgress {
            phase,
            percent: percent.min(100),
            completed,
            total,
        };
        if self.last.is_none_or(|last| last.phase != phase)
            || self.reported_at.elapsed() >= Duration::from_millis(50)
        {
            if !(self.report)(progress) && !self.committing {
                self.canceled = true;
                return Err(DataError::new(DataErrorCode::Canceled));
            }
            self.last = Some(progress);
            self.reported_at = Instant::now();
        }
        Ok(())
    }

    /// 最终提交闸门：先检测取消，再锁定原子替换阶段。
    pub fn commit(&mut self) -> Result<(), DataError> {
        self.check()?;
        self.committing = true;
        self.progress(DataPhase::Committing, 98, 0, 0)
    }

    pub(crate) fn residual(&mut self, path: PathBuf) {
        self.residual_paths.push(path);
    }

    /// 非致命临时清理失败的本机路径，只投影给用户，不写入诊断日志。
    pub fn take_residual_paths(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.residual_paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cancel_is_checked_before_but_not_after_commit() {
        let (sender, receiver) = crossbeam_channel::bounded(256);
        let mut control = DataTaskControl::new(receiver, |_| true);
        sender.send(()).unwrap();
        assert_eq!(
            control.commit().unwrap_err().code(),
            DataErrorCode::Canceled
        );
        let (sender, receiver) = crossbeam_channel::bounded(256);
        let mut control = DataTaskControl::new(receiver, |_| true);
        control.commit().unwrap();
        sender.send(()).unwrap();
        control.check().unwrap();
    }
}
