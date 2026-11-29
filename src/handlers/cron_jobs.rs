//! ZoneMinder 1.39.43's scheduled tasks (`CronJobs`). Behind `Feature::System`:
//! reading needs System View, changing needs System Edit, because a job runs
//! its command as ZoneMinder's web user.
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use garde::Validate;

use crate::dto::request::cron_jobs::{CreateCronJobRequest, UpdateCronJobRequest};
use crate::dto::response::cron_jobs::{CronJobResponse, CronJobSavedResponse};
use crate::error::{AppError, AppResponseError, AppResult};
use crate::server::state::AppState;
use crate::service::crontab::CrontabStatus;

/// List scheduled tasks.
#[utoipa::path(
    get,
    path = "/api/v3/cron-jobs",
    responses((status = 200, description = "Scheduled tasks, by id", body = Vec<CronJobResponse>)),
    tag = "CronJobs",
    security(("jwt" = []))
)]
pub async fn list_cron_jobs(
    State(state): State<AppState>,
) -> AppResult<Json<Vec<CronJobResponse>>> {
    Ok(Json(crate::service::cron_jobs::list(&state).await?))
}

/// Get a scheduled task.
#[utoipa::path(
    get,
    path = "/api/v3/cron-jobs/{id}",
    params(("id" = u32, Path, description = "Cron job id")),
    responses(
        (status = 200, description = "The scheduled task", body = CronJobResponse),
        (status = 404, description = "No such task", body = AppResponseError)
    ),
    tag = "CronJobs",
    security(("jwt" = []))
)]
pub async fn get_cron_job(
    State(state): State<AppState>,
    Path(id): Path<u32>,
) -> AppResult<Json<CronJobResponse>> {
    Ok(Json(crate::service::cron_jobs::get(&state, id).await?))
}

/// Add a scheduled task and rebuild the crontab.
///
/// The schedule and command are checked as ZoneMinder checks them before they
/// become a crontab line; a command outside `ZM_ALLOWED_COMMANDS` is refused
/// (403). The task is saved even when the crontab cannot be written: `crontab`
/// in the response says what happened.
#[utoipa::path(
    post,
    path = "/api/v3/cron-jobs",
    request_body = CreateCronJobRequest,
    responses(
        (status = 201, description = "Saved, with the crontab outcome", body = CronJobSavedResponse),
        (status = 400, description = "Not a schedule or command this can run", body = AppResponseError),
        (status = 403, description = "Command not in ZM_ALLOWED_COMMANDS", body = AppResponseError)
    ),
    tag = "CronJobs",
    security(("jwt" = []))
)]
pub async fn create_cron_job(
    State(state): State<AppState>,
    Json(req): Json<CreateCronJobRequest>,
) -> AppResult<(StatusCode, Json<CronJobSavedResponse>)> {
    req.validate().map_err(AppError::InvalidInputError)?;
    let saved = crate::service::cron_jobs::create(&state, req).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

/// Change a scheduled task and rebuild the crontab.
#[utoipa::path(
    patch,
    path = "/api/v3/cron-jobs/{id}",
    params(("id" = u32, Path, description = "Cron job id")),
    request_body = UpdateCronJobRequest,
    responses(
        (status = 200, description = "Saved, with the crontab outcome", body = CronJobSavedResponse),
        (status = 400, description = "Not a schedule or command this can run", body = AppResponseError),
        (status = 403, description = "Command not in ZM_ALLOWED_COMMANDS", body = AppResponseError),
        (status = 404, description = "No such task", body = AppResponseError)
    ),
    tag = "CronJobs",
    security(("jwt" = []))
)]
pub async fn update_cron_job(
    State(state): State<AppState>,
    Path(id): Path<u32>,
    Json(req): Json<UpdateCronJobRequest>,
) -> AppResult<Json<CronJobSavedResponse>> {
    req.validate().map_err(AppError::InvalidInputError)?;
    Ok(Json(
        crate::service::cron_jobs::update(&state, id, req).await?,
    ))
}

/// Delete a scheduled task and rebuild the crontab; answers with the crontab
/// outcome.
#[utoipa::path(
    delete,
    path = "/api/v3/cron-jobs/{id}",
    params(("id" = u32, Path, description = "Cron job id")),
    responses(
        (status = 200, description = "Deleted; the crontab outcome", body = CrontabStatus),
        (status = 404, description = "No such task", body = AppResponseError)
    ),
    tag = "CronJobs",
    security(("jwt" = []))
)]
pub async fn delete_cron_job(
    State(state): State<AppState>,
    Path(id): Path<u32>,
) -> AppResult<Json<CrontabStatus>> {
    Ok(Json(crate::service::cron_jobs::delete(&state, id).await?))
}

/// Rebuild ZoneMinder's crontab block from the scheduled tasks and the
/// scheduled monitor actions now, and report what it holds. The same rebuild
/// every change runs; useful after changing `ZM_ALLOWED_COMMANDS`, which
/// drops tasks it no longer allows, or to check why nothing runs.
#[utoipa::path(
    post,
    path = "/api/v3/cron-jobs/crontab",
    responses((status = 200, description = "The crontab outcome", body = CrontabStatus)),
    tag = "CronJobs",
    security(("jwt" = []))
)]
pub async fn rebuild_crontab(State(state): State<AppState>) -> AppResult<Json<CrontabStatus>> {
    Ok(Json(crate::service::crontab::rebuild(&state).await))
}
