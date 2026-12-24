//! Mirrors `db/legacy/zm_update-1.39.62.sql`: `Monitors.CPUAffinity`, which
//! pins a monitor's worker threads to the CPUs that share a cache with its
//! capture thread. Off by default.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column_if_missing(
            m,
            "Monitors",
            "CPUAffinity",
            tinyint1(m, "CPUAffinity", Some(false))
                .not_null()
                .to_owned(),
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
