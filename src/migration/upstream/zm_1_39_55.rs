//! Mirrors `db/legacy/zm_update-1.39.55.sql`: `Filters.AutoTag` and
//! `AutoTagId`, a filter action that tags the events it matches.

use sea_orm_migration::prelude::*;

use sea_orm::DatabaseBackend;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column_if_missing(
            m,
            "Filters",
            "AutoTag",
            ColumnDef::new(c("AutoTag"))
                .tiny_unsigned()
                .not_null()
                .default(0)
                .to_owned(),
        )
        .await?;
        let mut tag_id = ColumnDef::new(c("AutoTagId"));
        match backend(m) {
            DatabaseBackend::MySql => tag_id.big_unsigned(),
            _ => tag_id.big_integer(),
        };
        add_column_if_missing(
            m,
            "Filters",
            "AutoTagId",
            tag_id.not_null().default(0).to_owned(),
        )
        .await
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
