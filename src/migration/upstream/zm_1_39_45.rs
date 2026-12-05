//! Mirrors `db/legacy/zm_update-1.39.45.sql`: `Monitors.Go2RTCDisableBackChannel`,
//! whether go2rtc RTSP sources get `#backchannel=0` (some Dahua cameras stop
//! recording or answering ONVIF with the backchannel on). Defaults on, which
//! keeps the earlier behaviour.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column_if_missing(
            m,
            "Monitors",
            "Go2RTCDisableBackChannel",
            tinyint1(m, "Go2RTCDisableBackChannel", Some(true))
                .not_null()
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
