//! 数据库版本管理与迁移。

use rusqlite::{Connection, TransactionBehavior};

use super::schema::{SCHEMA_SQL, SCHEMA_VERSION};
use crate::storage::StorageError;

/// 每个迁移脚本把数据库从下标对应的版本升到下一个版本。
/// v1 由 [`SCHEMA_SQL`] 建立，所以这里从第二个版本开始留位。
const MIGRATIONS: &[&str] = &[];

/// 打开时执行迁移，返回迁移后的版本。
pub(crate) fn migrate(connection: &mut Connection) -> Result<u32, StorageError> {
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("not a database") || message.contains("file is not") {
                StorageError::Corrupt(message)
            } else {
                StorageError::Open(format!("read user_version: {error}"))
            }
        })?;
    if version > SCHEMA_VERSION {
        return Err(StorageError::SchemaTooNew);
    }
    if version == 0 {
        connection
            .execute_batch(SCHEMA_SQL)
            .map_err(|error| StorageError::Open(format!("create schema: {error}")))?;
        connection
            .pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(|error| StorageError::Open(format!("set user_version: {error}")))?;
        return Ok(SCHEMA_VERSION);
    }
    if version < SCHEMA_VERSION {
        let scripts = MIGRATIONS
            .get(version as usize..SCHEMA_VERSION as usize)
            .ok_or(StorageError::CannotMigrate)?;
        for (index, script) in scripts.iter().enumerate() {
            let target = version as usize + index + 1;
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|error| StorageError::Open(error.to_string()))?;
            transaction
                .execute_batch(script)
                .map_err(|error| StorageError::Open(error.to_string()))?;
            transaction
                .pragma_update(None, "user_version", target as u32)
                .map_err(|error| StorageError::Open(error.to_string()))?;
            transaction
                .commit()
                .map_err(|error| StorageError::Open(error.to_string()))?;
        }
    }
    Ok(SCHEMA_VERSION)
}
