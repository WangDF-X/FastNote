//! ARCH-04 §4.1：成功写事务与修订标记一起提交，备份自身元数据不计修订。

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::StoreError;

pub(crate) fn get(connection: &Connection, key: &str) -> Result<Option<String>, StoreError> {
    let value: Option<Option<String>> = connection.query_row(
        "SELECT CASE WHEN length(CAST(value AS BLOB))<=8192 THEN value ELSE NULL END FROM app_meta WHERE key=?1",
        [key], |row| row.get(0),
    ).optional()?;
    match value {
        Some(None) => Err(StoreError::integrity()),
        Some(value) => Ok(value),
        None => Ok(None),
    }
}

pub(crate) fn set(connection: &Connection, key: &str, value: &str) -> Result<(), StoreError> {
    connection.execute("INSERT INTO app_meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
    Ok(())
}

pub(crate) fn current(connection: &Connection) -> Result<u64, StoreError> {
    get(connection, "data_revision")?.map_or(Ok(0), |value| {
        value.parse().map_err(|_| StoreError::integrity())
    })
}

pub(crate) fn bump(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let next = current(tx)?
        .checked_add(1)
        .ok_or_else(StoreError::integrity)?;
    set(tx, "data_revision", &next.to_string())
}
