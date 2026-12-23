use crate::dto::request::snapshots::{CreateSnapshotRequest, UpdateSnapshotRequest};
use crate::dto::PaginationParams;
use crate::entity::snapshots::{ActiveModel, Column, Entity as Snapshots, Model as SnapshotModel};
use crate::entity::{events, snapshots_events};
use crate::error::AppResult;
use sea_orm::*;

/// The snapshots linked to an event for which `wanted` holds.
fn with_event(wanted: Option<sea_query::SimpleExpr>) -> sea_query::SelectStatement {
    let mut matching = sea_query::Query::select();
    matching.column(events::Column::Id).from(events::Entity);
    if let Some(wanted) = wanted {
        matching.and_where(wanted);
    }
    sea_query::Query::select()
        .column(snapshots_events::Column::SnapshotId)
        .from(snapshots_events::Entity)
        .and_where(snapshots_events::Column::EventId.in_subquery(matching))
        .to_owned()
}

/// Over `monitors` only, when given: the snapshots with an event of theirs,
/// and those with no events at all.
fn visible(monitors: Option<&[u32]>) -> Select<Snapshots> {
    let q = Snapshots::find();
    let Some(ids) = monitors else { return q };
    let theirs = events::Column::MonitorId.is_in(ids.iter().copied());
    q.filter(
        Condition::any()
            .add(Column::Id.in_subquery(with_event(Some(theirs))))
            .add(Column::Id.not_in_subquery(with_event(None))),
    )
}

/// Whether the snapshot has an event of a monitor that isn't one of
/// `monitors`.
pub async fn has_event_outside(
    db: &DatabaseConnection,
    id: u32,
    monitors: &[u32],
) -> AppResult<bool> {
    let others = events::Column::MonitorId.is_not_in(monitors.iter().copied());
    let n = Snapshots::find_by_id(id)
        .filter(Column::Id.in_subquery(with_event(Some(others))))
        .count(db)
        .await?;
    Ok(n > 0)
}

pub async fn find_paginated(
    db: &DatabaseConnection,
    params: &PaginationParams,
    monitors: Option<&[u32]>,
) -> AppResult<(Vec<SnapshotModel>, u64)> {
    let paginator = visible(monitors)
        .order_by_asc(Column::Id)
        .paginate(db, params.page_size());
    let total = paginator.num_items().await?;
    let items = paginator
        .fetch_page(params.page().saturating_sub(1))
        .await?;
    Ok((items, total))
}

pub async fn find_by_id(db: &DatabaseConnection, id: u32) -> AppResult<Option<SnapshotModel>> {
    Ok(Snapshots::find_by_id(id).one(db).await?)
}

/// [`find_by_id`], if it is visible over `monitors`.
pub async fn find_visible(
    db: &DatabaseConnection,
    id: u32,
    monitors: Option<&[u32]>,
) -> AppResult<Option<SnapshotModel>> {
    Ok(visible(monitors).filter(Column::Id.eq(id)).one(db).await?)
}

pub async fn create(
    db: &DatabaseConnection,
    req: &CreateSnapshotRequest,
) -> AppResult<SnapshotModel> {
    let am = ActiveModel {
        id: Default::default(),
        name: Set(req.name.clone()),
        description: Set(req.description.clone()),
        created_by: Set(req.created_by),
        created_on: Set(req.created_on.map(crate::util::time::db_datetime)),
    };
    Ok(am.insert(db).await?)
}

pub async fn update(
    db: &DatabaseConnection,
    id: u32,
    req: &UpdateSnapshotRequest,
) -> AppResult<Option<SnapshotModel>> {
    let Some(model) = find_by_id(db, id).await? else {
        return Ok(None);
    };
    let mut am: ActiveModel = model.into();

    if let Some(v) = &req.name {
        am.name = Set(Some(v.clone()));
    }
    if let Some(v) = &req.description {
        am.description = Set(Some(v.clone()));
    }
    if let Some(v) = req.created_by {
        am.created_by = Set(Some(v));
    }
    if let Some(v) = req.created_on {
        am.created_on = Set(Some(crate::util::time::db_datetime(v)));
    }

    let updated = am.update(db).await?;
    Ok(Some(updated))
}

pub async fn delete_by_id(db: &DatabaseConnection, id: u32) -> AppResult<bool> {
    let res = Snapshots::delete_by_id(id).exec(db).await?;
    Ok(res.rows_affected > 0)
}
