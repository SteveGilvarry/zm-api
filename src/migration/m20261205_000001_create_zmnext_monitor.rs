//! Create the zm-api-owned `zmnext_monitor` table.
//!
//! One row per monitor that has ever been switched to zm-next; `enabled` says
//! whether it runs on a zm-next worker (`zm-core`) or on legacy `zmc`. A monitor
//! with no row runs on `zmc`.
//!
//! The flag used to be a `Monitors.UseZmNext` column that a ZoneMinder fork
//! migration was meant to add. No release ever added it, so the flag now lives
//! in a table zm-api owns. A database where that column was added by hand has
//! its set flags copied across once, here.
//!
//! `monitor_id` is a logical FK to `Monitors.Id` with no hard constraint, like
//! `monitor_pipeline`.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

fn zmnext_monitor_table() -> TableCreateStatement {
    Table::create()
        .table(ZmnextMonitor::Table)
        .if_not_exists()
        .col(
            ColumnDef::new(ZmnextMonitor::MonitorId)
                .unsigned()
                .not_null()
                .primary_key(),
        )
        .col(ColumnDef::new(ZmnextMonitor::Enabled).boolean().not_null())
        .col(
            ColumnDef::new(ZmnextMonitor::UpdatedAt)
                .date_time()
                .not_null(),
        )
        .to_owned()
}

/// Copies every set `Monitors.UseZmNext` into `zmnext_monitor`. Only run when
/// that column exists and the new table is empty.
fn copy_legacy_flags() -> InsertStatement {
    Query::insert()
        .into_table(ZmnextMonitor::Table)
        .columns([
            ZmnextMonitor::MonitorId,
            ZmnextMonitor::Enabled,
            ZmnextMonitor::UpdatedAt,
        ])
        .select_from(
            Query::select()
                .column(Monitors::Id)
                .expr(Expr::val(true))
                .expr(Expr::current_timestamp())
                .from(Monitors::Table)
                .and_where(Expr::col(Monitors::UseZmNext).ne(0))
                .to_owned(),
        )
        .expect("three columns, three selected values")
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(zmnext_monitor_table()).await?;
        // `Monitors` is spelt with the case ZoneMinder created it in.
        if manager.has_column("Monitors", "UseZmNext").await? {
            manager.exec_stmt(copy_legacy_flags()).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(ZmnextMonitor::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum ZmnextMonitor {
    #[sea_orm(iden = "zmnext_monitor")]
    Table,
    #[sea_orm(iden = "monitor_id")]
    MonitorId,
    #[sea_orm(iden = "enabled")]
    Enabled,
    #[sea_orm(iden = "updated_at")]
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Monitors {
    #[sea_orm(iden = "Monitors")]
    Table,
    #[sea_orm(iden = "Id")]
    Id,
    #[sea_orm(iden = "UseZmNext")]
    UseZmNext,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::sea_query::{MysqlQueryBuilder, PostgresQueryBuilder};

    #[test]
    fn table_ddl_has_expected_columns() {
        for sql in [
            zmnext_monitor_table().to_string(MysqlQueryBuilder),
            zmnext_monitor_table().to_string(PostgresQueryBuilder),
        ] {
            let sql = sql.to_lowercase();
            assert!(sql.contains("zmnext_monitor"), "{sql}");
            assert!(
                sql.contains("monitor_id") && sql.contains("primary key"),
                "{sql}"
            );
            assert!(sql.contains("enabled") && sql.contains("bool"), "{sql}");
        }
    }

    #[test]
    fn legacy_copy_takes_only_set_flags() {
        let mysql = copy_legacy_flags().to_string(MysqlQueryBuilder);
        assert_eq!(
            mysql,
            "INSERT INTO `zmnext_monitor` (`monitor_id`, `enabled`, `updated_at`) \
             SELECT `Id`, TRUE, CURRENT_TIMESTAMP FROM `Monitors` WHERE `UseZmNext` <> 0"
        );
        let pg = copy_legacy_flags().to_string(PostgresQueryBuilder);
        assert!(
            pg.contains(r#"FROM "Monitors" WHERE "UseZmNext" <> 0"#),
            "{pg}"
        );
    }
}
