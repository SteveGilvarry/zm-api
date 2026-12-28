//! Mirrors `db/legacy/zm_update-1.39.63.sql`: `Monitors.LastWidth` and
//! `LastHeight`, the last size zmc took from the camera. It does that for an
//! Ffmpeg monitor whose `Width` and `Height` are 0.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for column in ["LastWidth", "LastHeight"] {
            add_column_if_missing(
                m,
                "Monitors",
                column,
                ColumnDef::new(c(column))
                    .small_unsigned()
                    .not_null()
                    .default("0")
                    .to_owned(),
            )
            .await?;
        }
        Ok(())
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
