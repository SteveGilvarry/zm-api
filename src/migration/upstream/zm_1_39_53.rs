//! Mirrors `db/legacy/zm_update-1.39.53.sql`: three monitor presets pointed
//! at the wrong Controls entry. Each is moved only while it still points at
//! the wrong one, so a preset an operator re-pointed is left alone.

use sea_orm_migration::prelude::*;

use sea_orm::DatabaseBackend;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// `(SELECT MIN(Id) FROM Controls WHERE Name = name)`. `MonitorPresets.ControlId`
/// is a varchar: MySQL converts the integer as upstream relies on, Postgres
/// needs the cast.
fn control_id(m: &SchemaManager<'_>, name: &str) -> SimpleExpr {
    let id = SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .expr(Func::min(Expr::col(c("Id"))))
                .from(t("Controls"))
                .and_where(Expr::col(c("Name")).eq(name))
                .to_owned()
                .into(),
        ),
    );
    match backend(m) {
        DatabaseBackend::MySql => id,
        _ => id.cast_as(Alias::new("VARCHAR")),
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for (preset, right, wrong) in [
            (
                "Foscam FI9821W FFMPEG H.264",
                "Foscam FI9821W",
                "Foscam FI8908W",
            ),
            (
                "Loftek Sentinel PTZ, 640x480, mjpeg",
                "Loftek Sentinel",
                "Foscam FI9821W",
            ),
            (
                "SunEyes SP-P1802SWPTZ",
                "SunEyes SP-P1802SWPTZ",
                "WanscamPT",
            ),
        ] {
            exec_stmt(
                m,
                Query::update()
                    .table(t("MonitorPresets"))
                    .value(c("ControlId"), control_id(m, right))
                    .and_where(Expr::col(c("Name")).eq(preset))
                    .and_where(Expr::col(c("ControlId")).eq(control_id(m, wrong))),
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
