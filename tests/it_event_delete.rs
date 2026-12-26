//! End-to-end coverage for `DELETE /api/v3/events/{id}`.
//!
//! The delete must remove the event's on-disk media directory **and** its child
//! DB rows (frames, per-period stats — which have no FK cascade), not just the
//! `Events` row. This drives the full HTTP stack against a real event whose
//! media lives in a tempdir-backed `Storage`.
//!
//! Requires the test database — run with:
//!   APP_PROFILE=test-db cargo test --test it_event_delete -- --include-ignored

use crate::common;

use common::fixtures::{insert_monitor, insert_storage, unique_name, RowGuard};
use common::harness::{superuser_token, TestApp};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    Set,
};
use zm_api::entity::sea_orm_active_enums::Scheme;
use zm_api::entity::{event_data, event_summaries, events, stats, storage};
use zm_api::repo::events::{count_new, delete_with_children, set_disk_space, IfArchived, Removal};

fn guard_event(id: u64) -> RowGuard {
    RowGuard::new(format!("Events#{id}"), move |db| async move {
        let _ = zm_api::entity::events::Entity::delete_by_id(id)
            .exec(&db)
            .await;
    })
}

/// Insert a finished event pinned to a specific storage + scheme.
async fn insert_event_on_storage(
    db: &DatabaseConnection,
    monitor_id: u32,
    storage_id: u16,
    scheme: Scheme,
    label: &str,
) -> u64 {
    let now = zm_api::util::time::db_utc_now();
    zm_api::entity::events::ActiveModel {
        monitor_id: Set(monitor_id),
        storage_id: Set(Some(storage_id)),
        state_id: Set(1),
        name: Set(unique_name(label)),
        scheme: Set(scheme),
        start_date_time: Set(Some(now)),
        end_date_time: Set(Some(now)),
        ..Default::default()
    }
    .insert(db)
    .await
    .expect("insert event")
    .id
}

async fn insert_frame(db: &DatabaseConnection, event_id: u64, frame_id: u32) {
    zm_api::entity::frames::ActiveModel {
        event_id: Set(event_id),
        frame_id: Set(frame_id),
        ..Default::default()
    }
    .insert(db)
    .await
    .expect("insert frame");
}

async fn frame_count(db: &DatabaseConnection, event_id: u64) -> u64 {
    zm_api::entity::frames::Entity::find()
        .filter(zm_api::entity::frames::Column::EventId.eq(event_id))
        .count(db)
        .await
        .expect("count frames")
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn delete_event_removes_media_directory_and_child_rows() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let tmp = tempfile::tempdir().expect("tempdir");

    let monitor = insert_monitor(&app.db, "EvtDelMon")
        .await
        .expect("insert monitor");
    let _mg = RowGuard::monitor(monitor.id);
    let storage = insert_storage(
        &app.db,
        "EvtDelStore",
        tmp.path().to_str().unwrap(),
        Scheme::Shallow,
    )
    .await
    .expect("insert storage");
    let _sg = RowGuard::storage(storage.id);

    let event_id =
        insert_event_on_storage(&app.db, monitor.id, storage.id, Scheme::Shallow, "EvtDel").await;
    let _eg = guard_event(event_id);
    insert_frame(&app.db, event_id, 1).await;
    insert_frame(&app.db, event_id, 2).await;

    // Shallow layout on disk: {root}/{monitor}/{event_id}/{event_id}-video.mp4
    let dir = tmp
        .path()
        .join(monitor.id.to_string())
        .join(event_id.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{event_id}-video.mp4")), b"video-bytes").unwrap();

    // Preconditions: media on disk and child rows present.
    assert!(dir.exists(), "precondition: media directory exists");
    assert_eq!(
        frame_count(&app.db, event_id).await,
        2,
        "precondition: frames exist"
    );

    let resp = app
        .delete(&format!("/api/v3/events/{event_id}"), &token)
        .await;
    assert!(
        resp.status().is_success(),
        "delete should succeed; status {} body {}",
        resp.status(),
        resp.text()
    );

    // Media directory removed.
    assert!(
        !dir.exists(),
        "the event's media directory must be gone after delete"
    );
    // Event row removed.
    assert!(
        zm_api::entity::events::Entity::find_by_id(event_id)
            .one(&app.db)
            .await
            .unwrap()
            .is_none(),
        "the event row must be gone"
    );
    // Child frame rows removed (delete_with_children), not orphaned.
    assert_eq!(
        frame_count(&app.db, event_id).await,
        0,
        "frames must be deleted together with the event"
    );
}

/// An event that takes up `bytes`, counted in its monitor's and its storage's
/// totals.
async fn insert_counted_event(
    db: &DatabaseConnection,
    monitor_id: u32,
    storage_id: u16,
    label: &str,
    bytes: u64,
) -> u64 {
    let id = insert_event_on_storage(db, monitor_id, storage_id, Scheme::Shallow, label).await;
    count_new(db, id, monitor_id, zm_api::util::time::db_utc_now())
        .await
        .expect("count event");
    set_disk_space(db, id, bytes).await.expect("set size");
    id
}

async fn storage_total(db: &DatabaseConnection, id: u16) -> Option<i64> {
    let row = storage::Entity::find_by_id(id).one(db).await.unwrap();
    row.expect("storage row").disk_space
}

/// `(events, bytes)` for the hour, day, week, month and in all.
async fn monitor_totals(db: &DatabaseConnection, id: u32) -> [(Option<i32>, Option<i64>); 5] {
    let row = event_summaries::Entity::find_by_id(id)
        .one(db)
        .await
        .unwrap()
        .expect("summary row");
    [
        (row.hour_events, row.hour_event_disk_space),
        (row.day_events, row.day_event_disk_space),
        (row.week_events, row.week_event_disk_space),
        (row.month_events, row.month_event_disk_space),
        (row.total_events, row.total_event_disk_space),
    ]
}

/// The trigger that lowers the hour, day, week and month counts goes by the
/// rows it deletes itself, so deleting those first left the counts too high.
/// Nothing lowered the storage's total.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn deleting_an_event_lowers_the_totals_it_was_counted_in() {
    let app = TestApp::spawn().await;
    let tmp = tempfile::tempdir().unwrap();
    let monitor = insert_monitor(&app.db, "EvtDelTotals").await.unwrap();
    let _mg = RowGuard::monitor(monitor.id);
    let path = tmp.path().to_str().unwrap();
    let st = insert_storage(&app.db, "EvtDelTotals", path, Scheme::Shallow)
        .await
        .unwrap();
    let _sg = RowGuard::storage(st.id);
    let gone = insert_counted_event(&app.db, monitor.id, st.id, "EvtDelGone", 700).await;
    let _g1 = guard_event(gone);
    let kept = insert_counted_event(&app.db, monitor.id, st.id, "EvtDelKept", 50).await;
    let _g2 = guard_event(kept);
    assert_eq!(storage_total(&app.db, st.id).await, Some(750));
    assert_eq!(
        monitor_totals(&app.db, monitor.id).await,
        [(Some(2), Some(750)); 5]
    );

    let resp = app
        .delete(&format!("/api/v3/events/{gone}"), &superuser_token())
        .await;
    assert_eq!(resp.status(), 204, "{}", resp.text());

    assert_eq!(storage_total(&app.db, st.id).await, Some(50));
    assert_eq!(
        monitor_totals(&app.db, monitor.id).await,
        [(Some(1), Some(50)); 5]
    );
}

/// Two requests to delete one event must not both give its space back.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn an_event_deleted_twice_at_once_is_counted_off_once() {
    let app = TestApp::spawn().await;
    let monitor = insert_monitor(&app.db, "EvtDelTwice").await.unwrap();
    let _mg = RowGuard::monitor(monitor.id);
    let st = insert_storage(&app.db, "EvtDelTwice", "/nonexistent", Scheme::Shallow)
        .await
        .unwrap();
    let _sg = RowGuard::storage(st.id);
    let kept = insert_counted_event(&app.db, monitor.id, st.id, "EvtDelTwiceKept", 1000).await;
    let _g1 = guard_event(kept);
    let gone = insert_counted_event(&app.db, monitor.id, st.id, "EvtDelTwice", 100).await;
    let _g2 = guard_event(gone);

    let delete = || delete_with_children(&app.db, gone, IfArchived::Keep);
    let (a, b) = tokio::join!(delete(), delete());
    let mut both = [a.unwrap(), b.unwrap()];
    both.sort();
    assert_eq!(both, [Removal::Removed, Removal::Missing]);
    assert_eq!(storage_total(&app.db, st.id).await, Some(1000));
}

/// `Stats` and `Event_Data` have no foreign key to `Events`.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn deleting_an_event_removes_its_stats_and_event_data() {
    let app = TestApp::spawn().await;
    let monitor = insert_monitor(&app.db, "EvtDelData").await.unwrap();
    let _mg = RowGuard::monitor(monitor.id);
    let id = insert_event_on_storage(&app.db, monitor.id, 0, Scheme::Shallow, "EvtDelData").await;
    let _eg = guard_event(id);
    event_data::ActiveModel {
        event_id: Set(Some(id)),
        monitor_id: Set(Some(monitor.id)),
        data: Set(Some("{}".into())),
        ..Default::default()
    }
    .insert(&app.db)
    .await
    .unwrap();

    stats::ActiveModel {
        event_id: Set(id),
        monitor_id: Set(monitor.id),
        ..Default::default()
    }
    .insert(&app.db)
    .await
    .unwrap();

    delete_with_children(&app.db, id, IfArchived::Keep)
        .await
        .unwrap();

    let left = stats::Entity::find()
        .filter(stats::Column::EventId.eq(id))
        .count(&app.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let left = event_data::Entity::find()
        .filter(event_data::Column::EventId.eq(id))
        .count(&app.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// ZoneMinder refuses to delete an archived event, in its console and its API.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn an_archived_event_is_not_deleted() {
    let app = TestApp::spawn().await;
    let tmp = tempfile::tempdir().unwrap();
    let monitor = insert_monitor(&app.db, "EvtDelArch").await.unwrap();
    let _mg = RowGuard::monitor(monitor.id);
    let path = tmp.path().to_str().unwrap();
    let st = insert_storage(&app.db, "EvtDelArch", path, Scheme::Shallow)
        .await
        .unwrap();
    let _sg = RowGuard::storage(st.id);
    let id =
        insert_event_on_storage(&app.db, monitor.id, st.id, Scheme::Shallow, "EvtDelArch").await;
    let _eg = guard_event(id);
    let archive = |archived| {
        events::ActiveModel {
            id: Set(id),
            archived: Set(archived),
            ..Default::default()
        }
        .update(&app.db)
    };
    archive(1).await.unwrap();
    let dir = tmp.path().join(format!("{}/{id}", monitor.id));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!("/api/v3/events/{id}");

    let resp = app.delete(&url, &superuser_token()).await;
    assert_eq!(resp.status(), 409, "{}", resp.text());
    assert!(dir.exists(), "its files stay");
    let row = events::Entity::find_by_id(id).one(&app.db).await.unwrap();
    assert!(row.is_some(), "its row stays");

    archive(0).await.unwrap();
    let resp = app.delete(&url, &superuser_token()).await;
    assert_eq!(resp.status(), 204, "{}", resp.text());
    assert!(!dir.exists());
}

/// An event copied to a second storage area leaves both, except one whose
/// `DoDelete` is off.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn deleting_an_event_removes_its_copy_on_the_secondary_storage() {
    let app = TestApp::spawn().await;
    let (tmp, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let monitor = insert_monitor(&app.db, "EvtDelSecond").await.unwrap();
    let _mg = RowGuard::monitor(monitor.id);
    let path = tmp.path().to_str().unwrap();
    let st = insert_storage(&app.db, "EvtDelFirst", path, Scheme::Shallow)
        .await
        .unwrap();
    let _sg = RowGuard::storage(st.id);
    let path = second.path().to_str().unwrap();
    let st2 = insert_storage(&app.db, "EvtDelSecond", path, Scheme::Shallow)
        .await
        .unwrap();
    let _sg2 = RowGuard::storage(st2.id);

    for do_delete in [1, 0] {
        storage::ActiveModel {
            id: Set(st2.id),
            do_delete: Set(do_delete),
            ..Default::default()
        }
        .update(&app.db)
        .await
        .unwrap();
        let id =
            insert_event_on_storage(&app.db, monitor.id, st.id, Scheme::Shallow, "EvtDel2nd").await;
        let _eg = guard_event(id);
        events::ActiveModel {
            id: Set(id),
            secondary_storage_id: Set(Some(st2.id)),
            ..Default::default()
        }
        .update(&app.db)
        .await
        .unwrap();
        let copies = [&tmp, &second].map(|t| t.path().join(format!("{}/{id}", monitor.id)));
        for dir in &copies {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("video.mp4"), b"x").unwrap();
        }

        let resp = app
            .delete(&format!("/api/v3/events/{id}"), &superuser_token())
            .await;
        assert_eq!(resp.status(), 204, "{}", resp.text());
        assert!(!copies[0].exists());
        assert_eq!(copies[1].exists(), do_delete == 0, "DoDelete={do_delete}");
    }
}

/// The database ends a deadlock by rolling one side back. A delete that loses
/// is tried again.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_delete_that_loses_a_deadlock_is_tried_again() {
    use sea_orm::{QuerySelect, TransactionTrait};
    let app = TestApp::spawn().await;
    let monitor = insert_monitor(&app.db, "EvtDelLock").await.unwrap();
    let _mg = RowGuard::monitor(monitor.id);
    let id = insert_counted_event(&app.db, monitor.id, 0, "EvtDelLock", 10).await;
    let _eg = guard_event(id);

    // The other side has more to undo, so the delete is the one rolled back.
    let other = app.db.begin().await.unwrap();
    zm_api::entity::frames::Entity::insert_many((1..=300).map(|n| {
        zm_api::entity::frames::ActiveModel {
            event_id: Set(id + 1_000_000),
            frame_id: Set(n),
            ..Default::default()
        }
    }))
    .exec_without_returning(&other)
    .await
    .unwrap();
    event_summaries::Entity::find_by_id(monitor.id)
        .lock_exclusive()
        .one(&other)
        .await
        .unwrap();

    let db = app.db.clone();
    let delete = tokio::spawn(async move { delete_with_children(&db, id, IfArchived::Keep).await });
    // Until the delete holds the event and waits for the summary.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    events::Entity::find_by_id(id)
        .lock_exclusive()
        .one(&other)
        .await
        .expect("the delete gives way");
    other.rollback().await.unwrap();

    assert_eq!(delete.await.unwrap().unwrap(), Removal::Removed);
}
