//! DATA-04：隔离 Release 仓储进程的任务资源实测，不启动桌面，也不设活动峰值门槛。

use std::fs;
use std::mem::size_of;
use std::path::Path;
use std::time::Instant;

use fastnote_core::data::DataPhase;
use fastnote_store::data::{DataErrorCode, DataTaskControl};
use fastnote_store::SqliteSettings;
use rusqlite::{params, Connection, TransactionBehavior};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

use super::support::{now, processor, temporary, utc};

const NOTES: u64 = 32_000;
const NOTE_BYTES: u64 = 16 * 1024;
const TEXT_BYTES: u64 = NOTES * NOTE_BYTES; // 500 MiB，不包括 JSON/SQLite 开销。

fn sample(stage: &str, started: Instant) {
    let mut memory = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let mut handles = 0;
    // SAFETY: 当前进程伪句柄只借用；输出缓冲区布局/大小对应 API，调用不保存指针。
    unsafe {
        let process = GetCurrentProcess();
        assert!(K32GetProcessMemoryInfo(
            process,
            std::ptr::from_mut(&mut memory).cast(),
            memory.cb
        )
        .as_bool());
        GetProcessHandleCount(process, &mut handles).unwrap();
    }
    // PeakWorkingSetSize 是本测试进程启动以来的累计最大值；不清空工作集或操作其它进程。
    println!("FNZIP_RESOURCE stage={stage} elapsed_ms={} rss_bytes={} lifetime_peak_rss_bytes={} private_bytes={} handles={handles}", started.elapsed().as_millis(), memory.WorkingSetSize, memory.PeakWorkingSetSize, memory.PrivateUsage);
}

fn seed(path: &Path) {
    let mut state = 7u32;
    let content: String = (0..NOTE_BYTES)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            char::from(b'a' + ((state >> 24) % 26) as u8)
        })
        .collect();
    let mut connection = Connection::open(path).unwrap();
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    {
        let mut statement = tx
            .prepare(
                "INSERT INTO notes(id,name,content,created_at,updated_at) VALUES(?1,?2,?3,?4,?4)",
            )
            .unwrap();
        for number in 1..=NOTES {
            statement
                .execute(params![
                    format!("019a0fff-aaaa-7000-8000-{number:012x}"),
                    format!("fake-{number}"),
                    content,
                    now().to_rfc3339()
                ])
                .unwrap();
        }
    }
    tx.execute(
        "UPDATE app_meta SET value='1' WHERE key='data_revision'",
        [],
    )
    .unwrap();
    tx.commit().unwrap();
}

#[test]
#[ignore = "500 MiB 隔离资源实测：使用 --release --ignored --exact --nocapture 单独运行，需至少 4 GiB 空闲磁盘"]
fn test_500_mib_transfer_records_peak_and_cleans_success_cancel_and_failed_tasks() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    assert!(fastnote_store::data::available_space(root.path()).unwrap() >= 4 * 1024 * 1024 * 1024);
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    seed(&path);
    store.checkpoint().unwrap();
    let started = Instant::now();
    sample("baseline", started);
    let archive = root.path().join("success.fnzip");
    let prepared = store
        .prepare_export(&archive, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(prepared.info.counts.notes, NOTES);
    sample("export_preview_released_metadata", started);
    let info = store
        .finish_export(prepared, processor, &mut DataTaskControl::silent())
        .unwrap();
    sample("export_done", started);
    assert!(temporary(root.path()).is_empty());
    let prepared = store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    sample("import_preview_released_metadata", started);
    let built = store
        .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    let built = fastnote_store::fnzip::prepare_import_baseline(
        built,
        now(),
        now().naive_utc(),
        utc,
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    let mut owner = Some(store);
    fastnote_store::fnzip::install_import(
        &mut owner,
        built,
        &path,
        now(),
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    assert!(owner.is_none());
    let mut store = SqliteSettings::open(&path, now()).unwrap();
    store.complete_data_restart_startup().unwrap();
    {
        let connection = Connection::open(&path).unwrap();
        assert_eq!(
            connection
                .query_row::<i64, _, _>(
                    "SELECT sum(length(CAST(content AS BLOB))) FROM notes",
                    [],
                    |row| row.get(0)
                )
                .unwrap(),
            i64::try_from(TEXT_BYTES).unwrap()
        );
        assert_eq!(
            connection
                .query_row::<i64, _, _>("SELECT count(*) FROM notes", [], |row| row.get(0))
                .unwrap(),
            i64::try_from(NOTES).unwrap()
        );
    }
    sample("import_done", started);
    assert!(temporary(root.path()).is_empty());

    let canceled = root.path().join("canceled.fnzip");
    let prepared = store
        .prepare_export(&canceled, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    let mut control = DataTaskControl::new(crossbeam_channel::never(), |progress| {
        !(progress.phase == DataPhase::Writing && progress.percent >= 40)
    });
    assert_eq!(
        store
            .finish_export(prepared, processor, &mut control)
            .err()
            .unwrap()
            .code(),
        DataErrorCode::Canceled
    );
    assert!(!canceled.exists() && temporary(root.path()).is_empty());
    sample("export_canceled", started);
    let mut control = DataTaskControl::new(crossbeam_channel::never(), |progress| {
        !(progress.phase == DataPhase::Checking && progress.percent >= 60)
    });
    assert_eq!(
        store
            .prepare_import(&info.path, processor, &mut control)
            .err()
            .unwrap()
            .code(),
        DataErrorCode::Canceled
    );
    assert!(temporary(root.path()).is_empty());
    sample("import_preview_canceled", started);

    {
        let connection = Connection::open(&path).unwrap();
        // 保持真实 SQLite 约束启用：元数据合法、PNG 截断，在读取全部小记后失败。
        connection.execute_batch("BEGIN IMMEDIATE;
            INSERT INTO journal_entries(id,entry_date,content,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000010000','2026-11-24','','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
            INSERT INTO journal_attachments(id,entry_date,position,media_type,width,height,byte_size,thumbnail_size,created_at) VALUES('019a0fff-aaaa-7000-8000-000000010001','2026-11-24',0,'image/png',1,1,8,3,'2026-11-24T10:00:00Z');
            INSERT INTO journal_attachment_data(attachment_id,bytes,thumbnail) VALUES('019a0fff-aaaa-7000-8000-000000010001',x'89504e470d0a1a0a',x'ffd8ff');
            COMMIT;").unwrap();
    }
    let failed = root.path().join("failed.fnzip");
    assert_eq!(
        store
            .prepare_export(&failed, now(), processor, &mut DataTaskControl::silent())
            .err()
            .unwrap()
            .code(),
        DataErrorCode::ExportFailed
    );
    assert!(!failed.exists() && temporary(root.path()).is_empty());
    sample("export_validation_failed", started);
    drop(store);
    sample("all_store_handles_released", started);
    println!(
        "FNZIP_RESOURCE text_bytes={TEXT_BYTES} archive_bytes={}",
        fs::metadata(&info.path).unwrap().len()
    );
}
