//! Mirrors `db/legacy/zm_update-1.39.43.sql`: the `CronJobs` table,
//! arbitrary commands on a schedule, written into the same block of the web
//! user's crontab as scheduled monitor actions. `ServerId` NULL means every
//! server runs the job.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        if table_exists(m, "CronJobs").await? {
            return Ok(());
        }
        create_table(
            m,
            Table::create()
                .table(t("CronJobs"))
                .col(autoinc_pk(m, "Id", false))
                .col(
                    ColumnDef::new(c("Name"))
                        .string_len(64)
                        .not_null()
                        .default(""),
                )
                .col(
                    ColumnDef::new(c("Enabled"))
                        .tiny_unsigned()
                        .not_null()
                        .default(1),
                )
                .col(
                    ColumnDef::new(c("Schedule"))
                        .string_len(64)
                        .not_null()
                        .default(""),
                )
                .col(ColumnDef::new(c("Command")).text().not_null())
                .col(ColumnDef::new(c("ServerId")).unsigned())
                .to_owned(),
            "CronJobs",
            &[("Enabled", &["Enabled"], false)],
        )
        .await
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
