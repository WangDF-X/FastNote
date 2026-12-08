//! 实例锁文件：记录 PID、进程启动时间与唤醒端口；只用于诊断与陈旧锁识别，不作为互斥依据。

use std::path::{Path, PathBuf};

const FILE_NAME: &str = "instance.lock";

/// 锁文件内容；进程启动时间用于识别 PID 重用。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct LockRecord {
    pub(super) pid: u32,
    pub(super) started: u64,
    pub(super) port: u16,
}

pub(super) fn path(directory: &Path) -> PathBuf {
    directory.join(FILE_NAME)
}

pub(super) fn format(record: LockRecord) -> String {
    format!(
        "pid={}\nstarted={}\nport={}\n",
        record.pid, record.started, record.port
    )
}

/// 解析锁文件；任何缺项、重复或非法值都视为不可信内容。
pub(super) fn parse(text: &str) -> Option<LockRecord> {
    let mut pid = None;
    let mut started = None;
    let mut port = None;
    for line in text.lines() {
        let (key, value) = line.split_once('=')?;
        match key {
            "pid" if pid.is_none() => pid = value.parse::<u32>().ok().filter(|value| *value != 0),
            "started" if started.is_none() => started = value.parse::<u64>().ok(),
            "port" if port.is_none() => {
                port = value.parse::<u16>().ok().filter(|value| *value != 0)
            }
            _ => return None,
        }
    }
    Some(LockRecord {
        pid: pid?,
        started: started?,
        port: port?,
    })
}

pub(super) fn read(directory: &Path) -> Option<LockRecord> {
    parse(&std::fs::read_to_string(path(directory)).ok()?)
}

pub(super) fn write(directory: &Path, record: LockRecord) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    std::fs::write(path(directory), format(record))
}

/// 只删除仍记录本进程信息的锁文件，避免误删接管者的新锁。
pub(super) fn remove_owned(directory: &Path, record: LockRecord) {
    if read(directory) == Some(record) {
        let _ = std::fs::remove_file(path(directory));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: LockRecord = LockRecord {
        pid: 4242,
        started: 133_500_000_000_000_000,
        port: 51_234,
    };

    #[test]
    fn test_record_round_trips_through_the_text_format() {
        assert_eq!(parse(&format(RECORD)), Some(RECORD));
    }

    #[test]
    fn test_incomplete_or_malformed_content_is_not_trusted() {
        for text in [
            "",
            "pid=4242\nstarted=1\n",
            "pid=4242\nport=51234\n",
            "pid=0\nstarted=1\nport=51234\n",
            "pid=4242\nstarted=1\nport=0\n",
            "pid=abc\nstarted=1\nport=51234\n",
            "pid=4242\nstarted=1\nport=99999\n",
            "pid=4242\npid=4243\nstarted=1\nport=51234\n",
            "pid=4242\nstarted=1\nport=51234\nunknown=1\n",
            "pid=4242\nstarted\nport=51234\n",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn test_write_read_and_remove_only_touch_the_owned_lock_file() {
        let directory =
            std::env::temp_dir().join(format!("fastnote-instance-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        write(&directory, RECORD).unwrap();
        assert_eq!(read(&directory), Some(RECORD));

        let successor = LockRecord {
            pid: RECORD.pid + 1,
            ..RECORD
        };
        write(&directory, successor).unwrap();
        remove_owned(&directory, RECORD);
        assert_eq!(read(&directory), Some(successor));

        remove_owned(&directory, successor);
        assert_eq!(read(&directory), None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn test_missing_directory_and_file_read_as_no_record() {
        let directory = std::env::temp_dir().join("fastnote-instance-lock-absent");
        let _ = std::fs::remove_dir_all(&directory);
        assert_eq!(read(&directory), None);
    }
}
