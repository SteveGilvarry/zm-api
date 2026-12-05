//! Requests for ZoneMinder 1.39.43's `CronJobs`: commands run on a schedule
//! from the ZoneMinder block of the web user's crontab.
use garde::Validate;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema, Validate)]
pub struct CreateCronJobRequest {
    /// Defaults to the command, cut to 64 characters, as ZoneMinder does.
    #[garde(inner(length(chars, max = 64)))]
    pub name: Option<String>,
    /// Defaults to true.
    #[garde(skip)]
    pub enabled: Option<bool>,
    /// Five-field cron spec (`0 3 * * *`): `*`, lists, ranges and steps, no
    /// names.
    #[garde(length(min = 1, max = 64))]
    pub schedule: String,
    /// Run as ZoneMinder's web user through a shell, verbatim. One line; a `%`
    /// must be written `\%` (cron's escape). Must also pass
    /// `ZM_ALLOWED_COMMANDS` when that is set.
    #[garde(length(min = 1, max = 4096))]
    pub command: String,
    /// Run on this server only; omitted or `null`, on every server.
    #[garde(skip)]
    pub server_id: Option<u32>,
}

/// Partial update: a field left out is unchanged.
#[derive(Debug, Default, Serialize, Deserialize, ToSchema, Validate)]
pub struct UpdateCronJobRequest {
    #[garde(inner(length(chars, max = 64)))]
    pub name: Option<String>,
    #[garde(skip)]
    pub enabled: Option<bool>,
    #[garde(inner(length(min = 1, max = 64)))]
    pub schedule: Option<String>,
    #[garde(inner(length(min = 1, max = 4096)))]
    pub command: Option<String>,
    /// `null` makes it run on every server.
    #[serde(default, deserialize_with = "crate::dto::serde_helpers::double_option")]
    #[schema(value_type = Option<u32>)]
    #[garde(skip)]
    pub server_id: Option<Option<u32>>,
}
