//! Handlers for the `Snapshots` table.
//!
//! `Snapshots` has no `monitor_id` column: a snapshot belongs to monitors
//! through the events linked to it in `Snapshots_Events`. A caller limited to
//! some monitors doesn't see a snapshot whose events are all on others, and
//! can't change one that has any such event. A snapshot with no events is
//! visible to everybody with Snapshots access.

use crate::dto::request::snapshots::{CreateSnapshotRequest, UpdateSnapshotRequest};
use crate::dto::response::snapshots::PaginatedSnapshotsResponse;
use crate::dto::response::SnapshotResponse;
use crate::dto::PaginationParams;
use crate::error::{AppError, AppResponseError, AppResult};
use crate::server::state::AppState;
use crate::service::monitor_acl::MonitorScope;
use crate::service::snapshots::Caller;
use crate::util::authz::{Feature, Level};
use crate::util::claim::UserClaims;
use axum::Extension;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use garde::Validate;

fn caller(claims: &UserClaims) -> Caller {
    Caller {
        uid: claims.uid,
        admin: claims.perms.level(Feature::System) >= Level::Edit,
    }
}

/// List all snapshots with pagination.
///
/// - Requires a valid JWT.
#[utoipa::path(
    get,
    path = "/api/v3/snapshots",
    params(
        ("page" = Option<u64>, Query, description = "Page number (1-indexed)", example = 1),
        ("page_size" = Option<u64>, Query, description = "Items per page (max 1000)", example = 25)
    ),
    responses((status = 200, description = "Paginated list of snapshots", body = PaginatedSnapshotsResponse)),
    tag = "Snapshots",
    security(("jwt" = []))
)]
pub async fn list_snapshots(
    State(state): State<AppState>,
    scope: MonitorScope,
    Query(params): Query<PaginationParams>,
) -> AppResult<Json<PaginatedSnapshotsResponse>> {
    let result = crate::service::snapshots::list_paginated(&state, &params, &scope).await?;
    Ok(Json(PaginatedSnapshotsResponse::from(result)))
}

/// Get a snapshot by id.
///
/// - Requires a valid JWT; responds 404 if not found.
#[utoipa::path(
    get,
    path = "/api/v3/snapshots/{id}",
    params(("id" = u32, Path, description = "Snapshot ID")),
    responses((status = 200, description = "Snapshot detail", body = SnapshotResponse)),
    tag = "Snapshots",
    security(("jwt" = []))
)]
pub async fn get_snapshot(
    Path(id): Path<u32>,
    State(state): State<AppState>,
    scope: MonitorScope,
) -> AppResult<Json<SnapshotResponse>> {
    let item = crate::service::snapshots::get_by_id(&state, id, &scope).await?;
    Ok(Json(item))
}

/// Create a new snapshot entry.
///
/// - Requires a valid JWT.
#[utoipa::path(
    post,
    path = "/api/v3/snapshots",
    request_body = CreateSnapshotRequest,
    responses((status = 201, description = "Created snapshot", body = SnapshotResponse)),
    tag = "Snapshots",
    security(("jwt" = []))
)]
pub async fn create_snapshot(
    State(state): State<AppState>,
    Extension(claims): Extension<UserClaims>,
    Json(req): Json<CreateSnapshotRequest>,
) -> AppResult<(axum::http::StatusCode, Json<SnapshotResponse>)> {
    req.validate().map_err(AppError::InvalidInputError)?;
    let item = crate::service::snapshots::create(&state, caller(&claims), req).await?;
    Ok((axum::http::StatusCode::CREATED, Json(item)))
}

/// Update a snapshot entry.
///
/// - Partial update.
/// - Requires a valid JWT.
#[utoipa::path(
    patch,
    path = "/api/v3/snapshots/{id}",
    params(("id" = u32, Path, description = "Snapshot ID")),
    request_body = UpdateSnapshotRequest,
    responses((status = 200, description = "Updated snapshot", body = SnapshotResponse), (status = 403, description = "It has events the caller can't see", body = AppResponseError)),
    tag = "Snapshots",
    security(("jwt" = []))
)]
pub async fn update_snapshot(
    Path(id): Path<u32>,
    State(state): State<AppState>,
    scope: MonitorScope,
    Extension(claims): Extension<UserClaims>,
    Json(req): Json<UpdateSnapshotRequest>,
) -> AppResult<Json<SnapshotResponse>> {
    req.validate().map_err(AppError::InvalidInputError)?;
    let item = crate::service::snapshots::update(&state, caller(&claims), id, req, &scope).await?;
    Ok(Json(item))
}

/// Delete a snapshot by id.
///
/// - Responds 204 on success, 404 if not found.
/// - Requires a valid JWT.
#[utoipa::path(
    delete,
    path = "/api/v3/snapshots/{id}",
    params(("id" = u32, Path, description = "Snapshot ID")),
    responses((status = 204, description = "Deleted snapshot"), (status = 403, description = "It has events the caller can't see", body = AppResponseError)),
    tag = "Snapshots",
    security(("jwt" = []))
)]
pub async fn delete_snapshot(
    Path(id): Path<u32>,
    State(state): State<AppState>,
    scope: MonitorScope,
) -> AppResult<axum::http::StatusCode> {
    crate::service::snapshots::delete(&state, id, &scope).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
