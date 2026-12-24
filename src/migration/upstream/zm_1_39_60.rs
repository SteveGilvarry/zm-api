//! Mirrors `db/legacy/zm_update-1.39.60.sql`: clears `Controls` flags for
//! commands the control module doesn't implement, which gave buttons that did
//! nothing.

use sea_orm_migration::prelude::*;

use super::controls::set_control_flags;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// (control name, protocol, the flags to clear).
const CLEARED: [(&str, &str, &[&str]); 8] = [
    ("Pelco-D", "PelcoD", &["CanAutoZoom", "CanAutoWhite"]),
    ("Pelco-P", "PelcoP", &["CanAutoZoom", "CanAutoWhite"]),
    ("ONVIF Camera", "ONVIF", &["CanMoveRel"]),
    ("ONVIF", "ONVIF", &["CanMoveRel"]),
    ("Maginon Supra IPC", "MaginonIPC", &["CanMoveRel"]),
    (
        "Floureon 1080P",
        "Floureon",
        &["CanAutoFocus", "CanAutoIris"],
    ),
    ("IOS Camera", "IPCAMIOS", &["HasPresets"]),
    ("Netcat ONVIF", "ONVIF", &["CanAutoWhite"]),
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for (name, protocol, flags) in CLEARED {
            set_control_flags(m, name, protocol, flags, 0).await?;
        }
        Ok(())
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}
