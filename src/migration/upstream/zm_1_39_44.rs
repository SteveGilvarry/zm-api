//! Mirrors `db/legacy/zm_update-1.39.44.sql`: Controls rows for the
//! HeroSpeed / LS Vision L5TW and L5BW turrets on the `Herospeed` protocol
//! (reset, reboot and the white floodlight; both are fixed, so no pan, tilt
//! or zoom). Guarded on `Name`, as upstream is, so a renamed entry keeps its
//! edit.

use sea_orm_migration::prelude::*;

use super::controls::insert_control;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for name in ["HeroSpeed L5TW", "HeroSpeed L5BW"] {
            insert_control(
                m,
                "Name",
                name,
                name,
                None,
                "Herospeed",
                &[("CanReset", 1), ("CanReboot", 1), ("CanLight", 1)],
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
