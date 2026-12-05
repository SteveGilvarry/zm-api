//! Mirrors `db/legacy/zm_update-1.39.42.sql`: scheduled monitor actions.
//! `MonitorActions.Schedule` holds a five-field cron spec, and `TriggerOn`
//! gains `Schedule` for actions that run at a time of day rather than on an
//! event.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const TRIGGER_ON: [&str; 6] = [
    "EventStart",
    "EventEnd",
    "Alarm",
    "AlarmEnd",
    "Manual",
    "Schedule",
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column_if_missing(
            m,
            "MonitorActions",
            "Schedule",
            ColumnDef::new(c("Schedule"))
                .string_len(64)
                .not_null()
                .default("")
                .to_owned(),
        )
        .await?;
        widen_enum(
            m,
            "MonitorActions",
            "TriggerOn",
            "monitor_actions_trigger_on",
            &TRIGGER_ON,
            enum_col("TriggerOn", "monitor_actions_trigger_on", &TRIGGER_ON)
                .not_null()
                .default("EventStart")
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
