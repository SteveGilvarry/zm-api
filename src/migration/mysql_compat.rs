//! Where MySQL proper and MariaDB differ in what DDL they accept. Hand
//! written, unlike the generated baseline that calls it.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DatabaseBackend, Statement};

/// Whether a MySQL-protocol server is MariaDB, from `VERSION()`
/// ("11.8.2-MariaDB-ubu2404" against MySQL's "8.4.3").
pub(crate) async fn is_mariadb(manager: &SchemaManager<'_>) -> Result<bool, DbErr> {
    let row = manager
        .get_connection()
        .query_one_raw(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT VERSION() AS v",
        ))
        .await?;
    let version = row
        .and_then(|r| r.try_get::<String>("", "v").ok())
        .unwrap_or_default();
    Ok(version.to_ascii_lowercase().contains("mariadb"))
}

/// `CREATE TABLE` SQL with the literal default taken off every TEXT, BLOB
/// and JSON column.
pub(crate) fn without_text_defaults(sql: &str) -> String {
    static RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(
            r"(?i)(\b(?:tiny|medium|long)?(?:text|blob)\b|\bjson\b)((?:\s+NOT)?\s+NULL)?\s+DEFAULT\s+'(?:[^'\\]|\\.|'')*'",
        )
        .expect("a valid pattern")
    });
    RE.replace_all(sql, "$1$2").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one such column in ZoneMinder's schema, as sea-query renders it.
    #[test]
    fn monitors_device_loses_its_default_and_nothing_else_changes() {
        let sql = "CREATE TABLE `Monitors` ( `Name` varchar(64) NOT NULL DEFAULT '', \
                   `Device` tinytext NOT NULL DEFAULT '', `Channel` tinyint unsigned NOT NULL DEFAULT 0 )";
        assert_eq!(
            without_text_defaults(sql),
            "CREATE TABLE `Monitors` ( `Name` varchar(64) NOT NULL DEFAULT '', \
             `Device` tinytext NOT NULL, `Channel` tinyint unsigned NOT NULL DEFAULT 0 )"
        );
    }

    #[test]
    fn other_defaults_are_kept() {
        let sql = "CREATE TABLE `T` ( `A` varchar(8) NOT NULL DEFAULT 'text', \
                   `B` text DEFAULT 'x', `C` longblob NULL DEFAULT '', `D` int DEFAULT 0 )";
        assert_eq!(
            without_text_defaults(sql),
            "CREATE TABLE `T` ( `A` varchar(8) NOT NULL DEFAULT 'text', \
             `B` text, `C` longblob NULL, `D` int DEFAULT 0 )"
        );
    }
}
