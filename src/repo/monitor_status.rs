use crate::dto::request::monitor_status::UpdateMonitorStatusRequest;
use crate::dto::PaginationParams;
use crate::entity::monitor_status::{
    ActiveModel, Entity as MonitorStatuses, Model as MonitorStatusModel,
};
use crate::entity::sea_orm_active_enums::Status;
use crate::error::{AppError, AppResult};
use rust_decimal::Decimal;
use sea_orm::*;
use std::str::FromStr;

/// Restrict a monitor-status query to a row-level ACL allowlist of monitors.
fn scoped(
    query: Select<MonitorStatuses>,
    monitor_filter: Option<&[u32]>,
) -> Select<MonitorStatuses> {
    use crate::entity::monitor_status::Column;
    match monitor_filter {
        None => query,
        Some(ids) => query.filter(Column::MonitorId.is_in(ids.iter().copied())),
    }
}

pub async fn find_all(
    db: &DatabaseConnection,
    monitor_filter: Option<&[u32]>,
) -> AppResult<Vec<MonitorStatusModel>> {
    Ok(scoped(MonitorStatuses::find(), monitor_filter)
        .all(db)
        .await?)
}

pub async fn find_paginated(
    db: &DatabaseConnection,
    params: &PaginationParams,
    monitor_filter: Option<&[u32]>,
) -> AppResult<(Vec<MonitorStatusModel>, u64)> {
    let paginator =
        scoped(MonitorStatuses::find(), monitor_filter).paginate(db, params.page_size());
    let total = paginator.num_items().await?;
    let items = paginator
        .fetch_page(params.page().saturating_sub(1))
        .await?;
    Ok((items, total))
}

pub async fn find_by_monitor_id(
    db: &DatabaseConnection,
    monitor_id: u32,
) -> AppResult<Option<MonitorStatusModel>> {
    Ok(MonitorStatuses::find_by_id(monitor_id).one(db).await?)
}

/// Write a monitor's row as zmc does, for a capture process that reports no
/// bandwidth.
pub async fn report(
    db: &DatabaseConnection,
    monitor_id: u32,
    status: Status,
    capture_fps: Decimal,
    analysis_fps: Decimal,
) -> AppResult<()> {
    use crate::entity::monitor_status::Column;
    MonitorStatuses::insert(ActiveModel {
        monitor_id: Set(monitor_id),
        status: Set(status),
        capture_fps: Set(capture_fps),
        analysis_fps: Set(analysis_fps),
        capture_bandwidth: Set(0),
        // The column's default is the database's clock, the one zmc writes and
        // readers compare with; ours may be in another time zone.
        updated_on: NotSet,
    })
    .on_conflict(
        sea_query::OnConflict::column(Column::MonitorId)
            .update_columns([
                Column::Status,
                Column::CaptureFps,
                Column::AnalysisFps,
                Column::CaptureBandwidth,
            ])
            .value(Column::UpdatedOn, sea_query::Expr::current_timestamp())
            .to_owned(),
    )
    .exec_without_returning(db)
    .await?;
    Ok(())
}

pub async fn update(
    db: &DatabaseConnection,
    monitor_id: u32,
    req: &UpdateMonitorStatusRequest,
) -> AppResult<Option<MonitorStatusModel>> {
    let Some(model) = find_by_monitor_id(db, monitor_id).await? else {
        return Ok(None);
    };
    let mut am: ActiveModel = model.into();

    if let Some(status_str) = &req.status {
        let status = match status_str.as_str() {
            "Unknown" => Status::Unknown,
            "NotRunning" => Status::NotRunning,
            "Running" => Status::Running,
            _ => {
                return Err(AppError::BadRequestError(format!(
                    "Invalid status: {}",
                    status_str
                )))
            }
        };
        am.status = Set(status);
    }
    if let Some(v) = &req.capture_fps {
        let decimal = Decimal::from_str(v)
            .map_err(|e| AppError::BadRequestError(format!("Invalid capture_fps: {}", e)))?;
        am.capture_fps = Set(decimal);
    }
    if let Some(v) = &req.analysis_fps {
        let decimal = Decimal::from_str(v)
            .map_err(|e| AppError::BadRequestError(format!("Invalid analysis_fps: {}", e)))?;
        am.analysis_fps = Set(decimal);
    }
    if let Some(v) = req.capture_bandwidth {
        am.capture_bandwidth = Set(v);
    }

    let updated = am.update(db).await?;
    Ok(Some(updated))
}
