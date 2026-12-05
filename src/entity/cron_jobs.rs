//! `SeaORM` Entity for ZoneMinder 1.39.43's `CronJobs`: a command run on a
//! schedule from the ZoneMinder block of the web user's crontab. Curated by
//! hand to match `zm_create.sql.in`.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "CronJobs")]
pub struct Model {
    #[sea_orm(column_name = "Id", primary_key)]
    pub id: u32,
    #[sea_orm(column_name = "Name")]
    pub name: String,
    #[sea_orm(column_name = "Enabled")]
    pub enabled: u8,
    /// Five-field cron spec.
    #[sea_orm(column_name = "Schedule")]
    pub schedule: String,
    /// Written verbatim into a crontab line and run as the web user.
    #[sea_orm(column_name = "Command", column_type = "Text")]
    pub command: String,
    /// `None`: every server runs it.
    #[sea_orm(column_name = "ServerId")]
    pub server_id: Option<u32>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
