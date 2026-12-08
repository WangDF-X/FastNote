//! ARCH-06 §8：单实例互斥、唤醒与陈旧锁接管。
//!
//! 互斥以命名互斥量为准（进程退出时内核自动释放），锁文件只记录 PID、启动时间与唤醒端口，
//! 用于唤醒与诊断；锁文件残留或写入失败都不会阻止应用启动。

mod channel;
mod lockfile;
mod mutex;

use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{bounded, Receiver};

use crate::windows::PlatformError;

use mutex::{InstanceMutex, Liveness, Ownership};

/// 第二实例请求原实例执行的动作；不含任何用户内容。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InstanceMessage {
    /// 显示主窗口并聚焦；`route` 为已通过 `is_valid_route_token` 的路由令牌。
    Show { route: Option<String> },
}

/// 启动时的单实例判定结果。
pub enum InstanceStart {
    /// 本进程成为唯一实例；守卫需在进程存活期间保持。
    Primary(InstanceGuard),
    /// 已有实例确认收到唤醒，本进程应立即以退出码 0 结束。
    HandedOver,
    /// 已有实例持有锁但未响应唤醒；不得启动第二份数据写入。
    Unresponsive,
}

/// 唤醒失败后等待原实例退出并接管锁的上限。
const TAKEOVER_TIMEOUT_MS: u32 = 2_000;
/// 唤醒重试次数与间隔；原实例可能正在完成上一条请求。
const WAKE_ATTEMPTS: usize = 3;
const WAKE_RETRY_DELAY: Duration = Duration::from_millis(150);
/// 与命令/事件通道一致的容量。
const QUEUE_CAPACITY: usize = 256;

/// 路由令牌是否可安全传输；应用层再决定它对应哪个既有路由。
pub fn is_valid_route_token(token: &str) -> bool {
    channel::is_valid_route_token(token)
}

/// 判定本进程是唯一实例，还是把唤醒交给已运行实例。
pub fn start_instance(
    directory: &Path,
    route: Option<&str>,
) -> Result<InstanceStart, PlatformError> {
    let mut mutex = InstanceMutex::open()?;
    if matches!(mutex.acquire(0)?, Ownership::Acquired) {
        return Ok(InstanceStart::Primary(InstanceGuard::primary(
            directory, mutex,
        )));
    }
    if let Some(record) = lockfile::read(directory) {
        for attempt in 1..=WAKE_ATTEMPTS {
            match channel::notify(record.port, route) {
                Ok(()) => return Ok(InstanceStart::HandedOver),
                Err(error) => tracing::warn!(
                    phase = "single_instance",
                    attempt,
                    kind = ?error.kind(),
                    "instance wake attempt failed"
                ),
            }
            thread::sleep(WAKE_RETRY_DELAY);
        }
    } else {
        tracing::warn!(
            phase = "single_instance",
            "instance lock file unreadable while another instance holds the lock"
        );
    }
    // 原实例可能正在退出；有界等待后接管，仍被占用则拒绝启动第二份写入。
    if matches!(mutex.acquire(TAKEOVER_TIMEOUT_MS)?, Ownership::Acquired) {
        tracing::warn!(
            phase = "single_instance",
            "took over an instance lock whose owner did not answer"
        );
        return Ok(InstanceStart::Primary(InstanceGuard::primary(
            directory, mutex,
        )));
    }
    Ok(InstanceStart::Unresponsive)
}

/// 唯一实例守卫；Drop 时停止监听、删除自己写入的锁文件并释放互斥量。
pub struct InstanceGuard {
    directory: PathBuf,
    /// 只为在守卫存活期间持有互斥量；释放由 Drop 完成。
    _mutex: InstanceMutex,
    record: Option<lockfile::LockRecord>,
    listener: Option<channel::Listener>,
    messages: Option<Receiver<InstanceMessage>>,
    forwarder: Option<JoinHandle<()>>,
    degraded: Option<&'static str>,
}

impl InstanceGuard {
    fn primary(directory: &Path, mutex: InstanceMutex) -> Self {
        let (sender, receiver) = bounded(QUEUE_CAPACITY);
        let mut guard = Self {
            directory: directory.to_path_buf(),
            _mutex: mutex,
            record: None,
            listener: None,
            messages: Some(receiver),
            forwarder: None,
            degraded: None,
        };
        let listener = match channel::spawn(sender) {
            Ok(listener) => listener,
            Err(error) => {
                tracing::warn!(
                    phase = "single_instance",
                    kind = ?error.kind(),
                    "wake listener unavailable; later launches cannot wake this instance"
                );
                guard.degraded = Some("wake_listener");
                return guard;
            }
        };
        let record = lockfile::LockRecord {
            pid: std::process::id(),
            started: mutex::current_start_time().unwrap_or_default(),
            port: listener.port(),
        };
        if let Some(previous) = lockfile::read(directory) {
            if mutex::liveness(previous.pid, previous.started) != Liveness::Running {
                tracing::info!(
                    phase = "single_instance",
                    "replacing a stale instance lock file"
                );
            }
        }
        match lockfile::write(directory, record) {
            Ok(()) => guard.record = Some(record),
            Err(error) => {
                tracing::warn!(
                    phase = "single_instance",
                    kind = ?error.kind(),
                    "instance lock file unavailable; later launches cannot wake this instance"
                );
                guard.degraded = Some("lock_file");
            }
        }
        guard.listener = Some(listener);
        guard
    }

    /// 单实例保护降级的原因；`None` 表示互斥、监听与锁文件均可用。
    pub fn degraded_reason(&self) -> Option<&'static str> {
        self.degraded
    }

    /// 在独立线程把唤醒请求交给应用层；注册前的请求保留在有界队列中。
    pub fn on_message(&mut self, handler: impl Fn(InstanceMessage) + Send + Sync + 'static) {
        let Some(receiver) = self.messages.take() else {
            return;
        };
        match thread::Builder::new()
            .name("fastnote-instance-wake".to_owned())
            .spawn(move || {
                while let Ok(message) = receiver.recv() {
                    handler(message);
                }
            }) {
            Ok(handle) => self.forwarder = Some(handle),
            Err(error) => tracing::warn!(
                phase = "single_instance",
                kind = ?error.kind(),
                "wake forwarding thread unavailable"
            ),
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // 先停止监听（释放发送端），再等待转发线程自然结束。
        self.listener.take();
        if let Some(handle) = self.forwarder.take() {
            let _ = handle.join();
        }
        if let Some(record) = self.record {
            lockfile::remove_owned(&self.directory, record);
        }
        // mutex 字段在 Drop 末尾释放拥有权并关闭句柄。
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("fastnote-instance-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    /// 命名互斥量是进程级对象且按线程拥有；所有触碰它的场景必须串行执行。
    #[test]
    fn test_single_instance_scenarios_run_in_sequence() {
        let primary_directory = directory("primary");
        let mut guard = match start_instance(&primary_directory, None).unwrap() {
            InstanceStart::Primary(guard) => guard,
            _ => panic!("first launch must own the instance lock"),
        };
        assert_eq!(guard.degraded_reason(), None);
        let record = lockfile::read(&primary_directory).expect("lock file");
        assert_eq!(record.pid, std::process::id());
        assert!(record.port > 0);

        // 第二次启动在同一进程的另一个线程模拟：唤醒已运行实例并以 HandedOver 结束。
        let (received_tx, received_rx) = bounded(1);
        guard.on_message(move |message| {
            let _ = received_tx.send(message);
        });
        let second = thread::spawn({
            let directory = primary_directory.clone();
            // 守卫含原生句柄且互斥量按线程拥有，只在线程内判定结果，不跨线程传递。
            move || {
                matches!(
                    start_instance(&directory, Some("today")),
                    Ok(InstanceStart::HandedOver)
                )
            }
        });
        assert!(second.join().unwrap());
        assert_eq!(
            received_rx.recv().unwrap(),
            InstanceMessage::Show {
                route: Some("today".to_owned())
            }
        );

        drop(guard);
        assert_eq!(lockfile::read(&primary_directory), None);
        let _ = std::fs::remove_dir_all(&primary_directory);

        // 持有互斥量但没有监听端口、也没有可读锁文件：拒绝启动第二份数据写入。
        let (ready_tx, ready_rx) = bounded(1);
        let (release_tx, release_rx) = bounded::<()>(1);
        let holder = thread::spawn(move || {
            let mut mutex = InstanceMutex::open().unwrap();
            assert_eq!(mutex.acquire(0).unwrap(), Ownership::Acquired);
            ready_tx.send(()).unwrap();
            let _ = release_rx.recv();
            drop(mutex);
        });
        ready_rx.recv().unwrap();
        let unresponsive_directory = directory("unresponsive");
        let outcome = start_instance(&unresponsive_directory, None).unwrap();
        assert!(matches!(outcome, InstanceStart::Unresponsive));
        let _ = release_tx.send(());
        let _ = holder.join();
        let _ = std::fs::remove_dir_all(&unresponsive_directory);
    }
}
