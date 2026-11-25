use std::fs;
use std::path::{Path, PathBuf};

use fastnote_core::{DateTime, Utc};
use fastnote_store::SqliteSettings;
use rusqlite::{Connection, OptionalExtension};

pub(super) fn now() -> DateTime<Utc> {
    "2026-11-24T10:00:00Z".parse().unwrap()
}

pub(super) const TASK: &str = "019a0fff-aaaa-7000-8000-000000000002";
pub(super) const NOTE: &str = "019a0fff-aaaa-7000-8000-000000000005";

pub(super) struct Fixture {
    pub store: SqliteSettings,
    pub path: PathBuf,
    pub manual: PathBuf,
    pub root: tempfile::TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let path = root.path().join("fake.db");
        let manual = root.path().join("manual");
        fs::create_dir(&manual).unwrap();
        let store = SqliteSettings::open(&path, now()).unwrap();
        let fixture = Self {
            store,
            path,
            manual,
            root,
        };
        fixture
            .external()
            .execute(
                "UPDATE app_settings SET value=?1 WHERE key='data.backup_dir'",
                [fixture.manual.to_str().unwrap()],
            )
            .unwrap();
        fixture
    }

    pub fn external(&self) -> Connection {
        let connection = Connection::open(&self.path).unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")
            .unwrap();
        connection
    }

    pub fn seed(&self) {
        self.external().execute_batch("BEGIN IMMEDIATE;
            INSERT INTO plans(id,name,description,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000001','假计划','假描述','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
            INSERT INTO tasks(id,plan_id,title,description,status,status_changed_at,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000002','019a0fff-aaaa-7000-8000-000000000001','假任务','假任务正文','todo','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
            INSERT INTO tasks(id,plan_id,title,status,status_changed_at,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000003','019a0fff-aaaa-7000-8000-000000000001','假前置','todo','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
            INSERT INTO task_dependencies VALUES('019a0fff-aaaa-7000-8000-000000000002','019a0fff-aaaa-7000-8000-000000000003','2026-11-24T10:00:00Z');
            INSERT INTO note_folders VALUES('019a0fff-aaaa-7000-8000-000000000004',NULL,'假文件夹','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
            INSERT INTO notes(id,content,created_at,updated_at,name,folder_id) VALUES('019a0fff-aaaa-7000-8000-000000000005','假小记正文','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z','假小记','019a0fff-aaaa-7000-8000-000000000004');
            INSERT INTO journal_entries VALUES('019a0fff-aaaa-7000-8000-000000000006','2026-11-24','假日记正文','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
            INSERT INTO journal_attachments VALUES('019a0fff-aaaa-7000-8000-000000000007','2026-11-24',0,'image/png',10,10,8,3,'2026-11-24T10:00:00Z');
            INSERT INTO journal_attachment_data VALUES('019a0fff-aaaa-7000-8000-000000000007',x'89504e470d0a1a0a',x'ffd8ff');
            INSERT INTO reminders(id,task_id,schedule_kind,local_time,next_fire_at,state,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000008','019a0fff-aaaa-7000-8000-000000000002','daily','09:00','2026-11-24T09:00:00Z','active','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
            INSERT INTO reminder_deliveries VALUES('019a0fff-aaaa-7000-8000-000000000009','019a0fff-aaaa-7000-8000-000000000008',1,'2026-11-23T09:00:00Z','submitted','2026-11-23T09:00:00Z');
            UPDATE app_meta SET value='7' WHERE key='data_revision';
            COMMIT;").unwrap();
        let connection = self.external();
        connection.execute_batch("UPDATE tasks SET sort_order=CASE WHEN id='019a0fff-aaaa-7000-8000-000000000002' THEN 1024 ELSE 2048 END;").unwrap();
        // 与真实仓储相同的 RFC 3339 序列化，便于乐观写入基线按原字符串匹配。
        for table in [
            "plans",
            "tasks",
            "notes",
            "journal_entries",
            "note_folders",
            "reminders",
        ] {
            for column in ["created_at", "updated_at"] {
                connection
                    .execute(
                        &format!("UPDATE {table} SET {column}=?1"),
                        [now().to_rfc3339()],
                    )
                    .unwrap();
            }
        }
    }
}

pub(super) fn meta(connection: &Connection, key: &str) -> Option<String> {
    connection
        .query_row("SELECT value FROM app_meta WHERE key=?1", [key], |row| {
            row.get(0)
        })
        .optional()
        .unwrap()
}

pub(super) fn files(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
}

pub(super) fn old_backup(path: &Path, conflict: bool) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(include_str!("../../migrations/m0001_init.sql"))
        .unwrap();
    connection.execute_batch("PRAGMA user_version=1;
        INSERT INTO schema_migrations VALUES(1,'2026-11-24T10:00:00Z','0.0.1');
        INSERT INTO app_meta VALUES('app_id','fastnote');
        INSERT INTO plans(id,name,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000001','旧假计划','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
        INSERT INTO app_meta VALUES('backup_created_at','2026-11-24T10:00:00Z');
        INSERT INTO app_meta VALUES('backup_app_version','0.0.1');
        INSERT INTO app_meta VALUES('backup_schema_version','1');
        INSERT INTO app_meta VALUES('backup_data_revision','0');
        INSERT INTO app_meta VALUES('backup_kind','manual');
        INSERT INTO app_meta VALUES('backup_counts','{\"plans\":1,\"tasks\":0,\"task_dependencies\":0,\"note_folders\":0,\"notes\":0,\"journals\":0,\"journal_attachments\":0,\"reminders\":0,\"reminder_deliveries\":0}');").unwrap();
    if conflict {
        connection
            .execute_batch("CREATE TABLE reminder_deliveries(fake TEXT);")
            .unwrap();
    }
}
