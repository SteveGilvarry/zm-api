//! A zm-next worker's events reach the database with nobody watching.
//!
//!   APP_PROFILE=test-db cargo test --test integration it_zmnext_events:: -- --include-ignored

use crate::common;

use std::sync::Arc;
use std::time::Duration;

use common::fixtures::{insert_monitor, RowGuard};
use common::test_db::{get_test_db, migrate_test_db};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zm_api::entity::{events, zmnext_monitor};
use zm_api::repo;
use zm_api::server::state::{live_services, AppState};
use zm_api::streaming::source::protocol::{
    build_control_message, EVENT_RECORDING_OPENING, MSG_TYPE_WORKER_HELLO,
};

const MSG_TYPE_EVENT: u8 = 0x06;

/// The event reader is started by the monitor's switch, not by a viewer, and
/// follows the switch while zm-api runs.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_recording_nobody_watches_becomes_an_event() {
    let db = get_test_db().await.expect("test database");
    migrate_test_db(&db).await;
    let monitor = insert_monitor(&db, "zmnext_events").await.unwrap();
    let _mon = RowGuard::monitor(monitor.id);

    let dir = tempfile::tempdir().unwrap();
    let mut config = (*AppState::for_test_with_db(db.clone()).config).clone();
    config.zmnext.enabled = true;
    config.streaming.enabled = true;
    config.streaming.zoneminder.socks_path = dir.path().to_string_lossy().into_owned();
    let _services = live_services(&config, &Arc::new(db.clone()), &None, &Default::default());

    let listener =
        tokio::net::UnixListener::bind(dir.path().join(format!("stream_{}.sock", monitor.id)))
            .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(500), listener.accept())
            .await
            .is_err(),
        "a monitor on zmc is left alone"
    );

    let now = zm_api::util::time::utc_now();
    repo::zmnext_monitor::set_enabled(&db, monitor.id, true, now)
        .await
        .unwrap();
    let (mut worker, _) = tokio::time::timeout(Duration::from_secs(10), listener.accept())
        .await
        .expect("zm-api connects without a viewer")
        .unwrap();

    let hello = serde_json::json!({
        "protocol": {"canonical": 1, "control": 1},
        "zm_next": {"version": "0.1.0", "commit": "abc1234"},
        "monitor_id": monitor.id, "state": "running", "plugins": [], "control_peer": true,
    });
    worker
        .write_all(&build_control_message(
            MSG_TYPE_WORKER_HELLO,
            0,
            hello.to_string().as_bytes(),
        ))
        .await
        .unwrap();
    let detail = br#"{"clip_token":"t1","trigger":"continuous"}"#;
    let mut opening = EVENT_RECORDING_OPENING.to_le_bytes().to_vec();
    opening.push(0x10);
    opening.extend_from_slice(&(detail.len() as u16).to_le_bytes());
    opening.extend_from_slice(detail);
    worker
        .write_all(&build_control_message(MSG_TYPE_EVENT, 1, &opening))
        .await
        .unwrap();

    let rows = || {
        events::Entity::find()
            .filter(events::Column::MonitorId.eq(monitor.id))
            .all(&db)
    };
    let mut found = Vec::new();
    for _ in 0..50 {
        found = rows().await.unwrap();
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(found.len(), 1, "one event for one recording");

    // Back to zmc: zm-api lets go of the socket.
    repo::zmnext_monitor::set_enabled(&db, monitor.id, false, now)
        .await
        .unwrap();
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), worker.read_to_end(&mut rest))
        .await
        .expect("the connection closes once the monitor is switched back")
        .unwrap();

    let _ = events::Entity::delete_many()
        .filter(events::Column::MonitorId.eq(monitor.id))
        .exec(&db)
        .await;
    let _ = zmnext_monitor::Entity::delete_by_id(monitor.id)
        .exec(&db)
        .await;
}
