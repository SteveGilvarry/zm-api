//! Responses for ZoneMinder 1.39.43's `CronJobs`.
use serde::Serialize;
use utoipa::ToSchema;

use crate::entity::cron_jobs::Model;
use crate::service::crontab::CrontabStatus;

#[derive(Debug, Serialize, ToSchema)]
pub struct CronJobResponse {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub schedule: String,
    pub command: String,
    /// `null`: every server runs it.
    pub server_id: Option<u32>,
}

impl From<&Model> for CronJobResponse {
    fn from(m: &Model) -> Self {
        Self {
            id: m.id,
            name: m.name.clone(),
            enabled: m.enabled != 0,
            schedule: m.schedule.clone(),
            command: m.command.clone(),
            server_id: m.server_id,
        }
    }
}

/// A saved job and what became of the crontab: the row is saved whether or
/// not the crontab could be written, so a client can tell the operator.
#[derive(Debug, Serialize, ToSchema)]
pub struct CronJobSavedResponse {
    pub job: CronJobResponse,
    pub crontab: CrontabStatus,
}
