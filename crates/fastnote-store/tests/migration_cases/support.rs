use std::path::Path;

use rusqlite::{params, Connection};

use super::now;

pub(super) fn create_v1(path: &Path) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(include_str!("../../migrations/m0001_init.sql"))
        .unwrap();
    connection
        .execute(
            "INSERT INTO app_meta(key, value) VALUES ('app_id', 'fastnote')",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO schema_migrations VALUES (1, ?1, '0.0.1')",
            [now().to_rfc3339()],
        )
        .unwrap();
    connection.pragma_update(None, "user_version", 1).unwrap();
    connection
        .execute(
            "INSERT INTO plans(id, name, created_at, updated_at) VALUES (?1, '假计划', ?2, ?2)",
            params!["019a0fff-aaaa-7000-8000-000000000001", now().to_rfc3339()],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO app_settings VALUES ('general.entry_mode', 'tray', ?1)",
            [now().to_rfc3339()],
        )
        .unwrap();
}
