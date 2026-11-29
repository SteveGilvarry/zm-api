//! Mirrors `db/legacy/zm_update-1.39.49.sql`: the Ffmpeg presets for Axis,
//! Vivotek and ACTi had their rtsp url in `Host` and no `Path`; move it to
//! `Path`.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        exec_stmt(
            m,
            Query::update()
                .table(t("MonitorPresets"))
                .value(c("Path"), Expr::col(c("Host")))
                .value(c("Host"), Option::<String>::None)
                .and_where(Expr::col(c("Type")).eq(enum_val("monitor_presets_type", "Ffmpeg")))
                .and_where(Expr::col(c("Path")).is_null())
                .and_where(Expr::col(c("Host")).like("rtsp://%")),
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
