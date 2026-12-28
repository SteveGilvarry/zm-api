use crate::dto::PaginationParams;
use crate::entity;
use crate::error::AppResult;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, ModelTrait,
    PaginatorTrait, QueryFilter,
};
use std::sync::Arc;

/// The width and height zmc captures at. Without a typed size it takes them
/// from the camera, and this is the last size it saw, or 0 before the first.
pub fn capture_size(m: &entity::monitors::Model) -> (u16, u16) {
    if m.width > 0 && m.height > 0 {
        (m.width, m.height)
    } else {
        (m.last_width, m.last_height)
    }
}

/// Whether zmc has yet to learn this monitor's size from its camera. It has no
/// shared memory until then.
pub fn waiting_for_size(m: &entity::monitors::Model) -> bool {
    let (width, height) = capture_size(m);
    m.r#type == entity::sea_orm_active_enums::MonitorType::Ffmpeg && (width == 0 || height == 0)
}

/// Monitor repository for database operations
pub struct MonitorRepository {
    db: Arc<DatabaseConnection>,
}

impl MonitorRepository {
    /// Create a new monitor repository
    pub fn new(db: Arc<DatabaseConnection>) -> Self {
        Self { db }
    }

    /// Find all active monitors
    pub async fn find_all_active_monitors(&self) -> AppResult<Vec<entity::monitors::Model>> {
        let monitors = entity::monitors::Entity::find()
            .filter(entity::monitors::Column::Enabled.eq(1))
            .all(self.db.as_ref())
            .await?;
        Ok(monitors)
    }

    /// Find all monitors (active and inactive)
    pub async fn find_all(&self) -> AppResult<Vec<entity::monitors::Model>> {
        let monitors = entity::monitors::Entity::find()
            .all(self.db.as_ref())
            .await?;
        Ok(monitors)
    }

    /// Find monitor by ID
    pub async fn find_by_id(&self, id: i32) -> AppResult<Option<entity::monitors::Model>> {
        let monitor = entity::monitors::Entity::find_by_id(id as u32)
            .one(self.db.as_ref())
            .await?;
        Ok(monitor)
    }
}

/// Restrict a `monitors` query to an allowlist of ids.
///
/// `monitor_filter` is `None` for unrestricted callers and `Some(ids)` for a
/// row-level ACL allowlist (see [`crate::service::monitor_acl`]).
fn scoped(
    query: sea_orm::Select<entity::monitors::Entity>,
    monitor_filter: Option<&[u32]>,
) -> sea_orm::Select<entity::monitors::Entity> {
    match monitor_filter {
        None => query,
        Some(ids) => query.filter(entity::monitors::Column::Id.is_in(ids.iter().copied())),
    }
}

/// Every monitor's id, soft-deleted ones included.
#[tracing::instrument(level = "debug", skip_all)]
pub async fn find_all_ids<C>(conn: &C) -> AppResult<Vec<u32>>
where
    C: ConnectionTrait,
{
    use sea_orm::QuerySelect;
    let ids = entity::monitors::Entity::find()
        .select_only()
        .column(entity::monitors::Column::Id)
        .into_tuple::<u32>()
        .all(conn)
        .await?;
    Ok(ids)
}

/// Of the monitors in `ids`, the ones not deleted, each with its `ServerId`.
pub async fn servers_of<C>(conn: &C, ids: &[u32]) -> AppResult<Vec<(u32, Option<u32>)>>
where
    C: ConnectionTrait,
{
    use entity::monitors::Column;
    use sea_orm::QuerySelect;
    Ok(entity::monitors::Entity::find()
        .select_only()
        .column(Column::Id)
        .column(Column::ServerId)
        .filter(Column::Id.is_in(ids.iter().copied()))
        .filter(Column::Deleted.eq(0))
        .into_tuple()
        .all(conn)
        .await?)
}

/// Find all monitors visible to the caller.
#[tracing::instrument(level = "debug", skip_all)]
pub async fn find_all<C>(
    conn: &C,
    monitor_filter: Option<&[u32]>,
) -> AppResult<Vec<entity::monitors::Model>>
where
    C: ConnectionTrait,
{
    let monitors = scoped(entity::monitors::Entity::find(), monitor_filter)
        .all(conn)
        .await?;
    Ok(monitors)
}

/// Find monitors with pagination, restricted to the caller's allowlist.
///
/// Soft-deleted rows (`Deleted = 1`) are left out unless `include_deleted`.
#[tracing::instrument(level = "debug", skip_all)]
pub async fn find_paginated<C>(
    conn: &C,
    params: &PaginationParams,
    monitor_filter: Option<&[u32]>,
    include_deleted: bool,
) -> AppResult<(Vec<entity::monitors::Model>, u64)>
where
    C: ConnectionTrait,
{
    let mut query = scoped(entity::monitors::Entity::find(), monitor_filter);
    if !include_deleted {
        query = query.filter(entity::monitors::Column::Deleted.eq(false));
    }
    let paginator = query.paginate(conn, params.page_size());
    let total = paginator.num_items().await?;
    let items = paginator
        .fetch_page(params.page().saturating_sub(1))
        .await?;
    Ok((items, total))
}

/// Find a monitor by its ID
#[tracing::instrument(level = "debug", skip_all)]
pub async fn find_by_id<C>(conn: &C, id: u32) -> AppResult<Option<entity::monitors::Model>>
where
    C: ConnectionTrait,
{
    let monitor = entity::monitors::Entity::find_by_id(id).one(conn).await?;
    Ok(monitor)
}

/// Create a new monitor
#[tracing::instrument(level = "debug", skip_all)]
pub async fn create<C>(
    conn: &C,
    monitor: entity::monitors::ActiveModel,
) -> AppResult<entity::monitors::Model>
where
    C: ConnectionTrait,
{
    let monitor = monitor.insert(conn).await?;
    Ok(monitor)
}

/// Update an existing monitor
#[tracing::instrument(level = "debug", skip_all)]
pub async fn update<C>(
    conn: &C,
    monitor: entity::monitors::ActiveModel,
) -> AppResult<entity::monitors::Model>
where
    C: ConnectionTrait,
{
    let monitor = monitor.update(conn).await?;
    Ok(monitor)
}

/// Delete a monitor by ID
#[tracing::instrument(level = "debug", skip_all)]
pub async fn delete<C>(conn: &C, monitor: entity::monitors::Model) -> AppResult<()>
where
    C: ConnectionTrait,
{
    monitor.delete(conn).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::sea_orm_active_enums::MonitorType;

    #[test]
    fn a_typed_size_comes_before_the_cameras() {
        let mut m = crate::ptz::manager::tests::test_monitor();
        m.r#type = MonitorType::Ffmpeg;
        (m.last_width, m.last_height) = (2560, 1440);
        assert_eq!(capture_size(&m), (1920, 1080));
        m.height = 0;
        assert_eq!(capture_size(&m), (2560, 1440));
        assert!(!waiting_for_size(&m));
        m.last_height = 0;
        assert!(waiting_for_size(&m));
        m.r#type = MonitorType::Local;
        assert!(!waiting_for_size(&m), "only Ffmpeg asks the camera");
    }
}
