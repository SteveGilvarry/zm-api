//! Mirrors `db/legacy/zm_update-1.39.61.sql`: the generic ONVIF controls
//! advertise relative moves again, now that the module does them, and rows on
//! the retired `TapoC520WS_ONVIF` module move to `ONVIF`.

use sea_orm_migration::prelude::*;

use super::controls::set_control_flags;
use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for name in ["ONVIF Camera", "ONVIF"] {
            set_control_flags(m, name, "ONVIF", &["CanMoveRel"], 1).await?;
        }
        exec_stmt(
            m,
            Query::update()
                .table(t("Controls"))
                .value(c("Protocol"), "ONVIF")
                .and_where(Expr::col(c("Protocol")).eq("TapoC520WS_ONVIF")),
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
