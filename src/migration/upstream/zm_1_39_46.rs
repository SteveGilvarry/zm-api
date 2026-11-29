//! Mirrors `db/legacy/zm_update-1.39.46.sql`: removes the stock
//! "Update DiskSpace" filter, no longer needed.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        exec_stmt(
            m,
            Query::delete()
                .from_table(t("Filters"))
                .and_where(Expr::col(c("Name")).eq("Update DiskSpace"))
                .and_where(Expr::col(c("UpdateDiskSpace")).eq(1)),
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
