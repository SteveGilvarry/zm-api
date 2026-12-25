//! zm-api-owned `zmnext_monitor` table: which monitors run on a zm-next worker.
//! Hand-written, not generated from ZoneMinder's schema (see
//! `src/migration/m20261205_000001_create_zmnext_monitor.rs`).

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "zmnext_monitor")]
pub struct Model {
    /// Logical FK to `Monitors.Id`.
    #[sea_orm(primary_key, auto_increment = false)]
    pub monitor_id: u32,
    /// True: the monitor runs on `zm-core`. False or no row: legacy `zmc`.
    pub enabled: bool,
    pub updated_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
