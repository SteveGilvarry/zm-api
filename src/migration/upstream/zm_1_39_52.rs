//! Mirrors `db/legacy/zm_update-1.39.52.sql`, which brings upgraded
//! databases in line with `zm_create.sql.in`. Everything here is already true
//! of a schema this crate creates; it is mirrored so a database stamped from
//! an older layout converges too, and each step is guarded as upstream's is:
//!
//! - `Monitors.Janus_Use_RTSP_Restream` / `Janus_RTSP_User`, renamed to
//!   `Restream` / `RTSP_User` by 1.37.80 but left behind, are dropped once the
//!   replacement exists.
//! - The foreign keys on `Stats.MonitorId` / `ZoneId` that 1.37.31 meant to
//!   remove go, then the `MonitorId` and `ZoneId` indexes; `EventId_ZoneId`
//!   replaces `EventId`.
//! - `Snapshot_Events_SnapshotId_idx` becomes `Snapshots_Events_SnapshotId_idx`
//!   and `Users_RoleId_idx` becomes `RoleId` (added before the old one is
//!   dropped, so the foreign key is never without an index).
//! - `Object_Types.Id` created as `int(11)` becomes `int(10)` (MySQL).

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for (old, new) in [
            ("Janus_Use_RTSP_Restream", "Restream"),
            ("Janus_RTSP_User", "RTSP_User"),
        ] {
            if column_exists(m, "Monitors", new).await? {
                drop_column_if_present(m, "Monitors", old).await?;
            }
        }

        drop_foreign_keys_to(m, "Stats", "Monitors").await?;
        drop_foreign_keys_to(m, "Stats", "Zones").await?;
        drop_index_if_present(m, "Stats", "MonitorId").await?;
        drop_index_if_present(m, "Stats", "ZoneId").await?;
        add_index_if_missing(m, "Stats", "EventId_ZoneId", &["EventId", "ZoneId"], false).await?;
        drop_index_if_present(m, "Stats", "EventId").await?;

        if index_exists(m, "Snapshots_Events", "Snapshot_Events_SnapshotId_idx").await? {
            add_index_if_missing(
                m,
                "Snapshots_Events",
                "Snapshots_Events_SnapshotId_idx",
                &["SnapshotId"],
                false,
            )
            .await?;
            drop_index_if_present(m, "Snapshots_Events", "Snapshot_Events_SnapshotId_idx").await?;
        }
        if index_exists(m, "Users", "Users_RoleId_idx").await?
            && !index_exists(m, "Users", "RoleId").await?
        {
            add_index_if_missing(m, "Users", "RoleId", &["RoleId"], false).await?;
            drop_index_if_present(m, "Users", "Users_RoleId_idx").await?;
        }

        if mysql_column_type(m, "Object_Types", "Id").await?.as_deref() == Some("int(11)") {
            run_raw(
                m,
                "ALTER TABLE `Object_Types` MODIFY `Id` int(10) NOT NULL AUTO_INCREMENT",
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
