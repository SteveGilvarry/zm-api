//! Mirrors `db/legacy/zm_update-1.39.56.sql`: `Users.Language` widens to
//! 16 characters, so every language ZoneMinder's web UI ships fits
//! (`big5_big5` is 9).

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        modify_column(
            m,
            "Users",
            ColumnDef::new(c("Language"))
                .string_len(16)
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
