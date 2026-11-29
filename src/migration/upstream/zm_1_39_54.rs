//! Mirrors `db/legacy/zm_update-1.39.54.sql`: `Zones.ObjectCoords`, the box
//! drawn round the smallest object that should alarm (`x1,y1 x2,y2` in percent
//! of the frame, like `Coords`), saved with the zone by the zone editor's test
//! panel.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column_if_missing(
            m,
            "Zones",
            "ObjectCoords",
            ColumnDef::new(c("ObjectCoords"))
                .string_len(64)
                .null()
                .to_owned(),
        )
        .await
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
