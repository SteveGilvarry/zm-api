//! Mirrors `db/legacy/zm_update-1.39.51.sql`: `Tags.Name` was latin1, so
//! names outside latin1 (CJK, emoji) could not be stored; it becomes utf8mb4
//! with a binary collation, keeping names case-sensitive and unique. MySQL
//! only: Postgres text has no per-column character set.

use sea_orm_migration::prelude::*;

use sea_orm::DatabaseBackend;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        if backend(m) != DatabaseBackend::MySql {
            return Ok(());
        }
        run_raw(
            m,
            "ALTER TABLE `Tags` MODIFY `Name` varchar(64) CHARACTER SET utf8mb4 \
             COLLATE utf8mb4_bin NOT NULL DEFAULT ''",
        )
        .await
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
