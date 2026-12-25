//! Mirrors `db/legacy/zm_update-1.39.59.sql`: the defaults of four `Monitors`
//! columns that databases created by 1.34 or earlier still have at that
//! release's values. Existing rows are not touched, and a schema this crate
//! creates has these defaults already.

use sea_orm::DatabaseBackend;
use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for (column, default) in [
            ("ImageBufferCount", "3"),
            ("WarmupCount", "0"),
            ("StreamReplayBuffer", "0"),
            ("LabelFormat", "NULL"),
        ] {
            let sql = match backend(m) {
                DatabaseBackend::MySql => {
                    format!("ALTER TABLE `Monitors` ALTER `{column}` SET DEFAULT {default}")
                }
                _ => format!(
                    "ALTER TABLE \"Monitors\" ALTER COLUMN \"{column}\" SET DEFAULT {default}"
                ),
            };
            run_raw(m, &sql).await?;
        }
        Ok(())
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
