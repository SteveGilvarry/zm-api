//! The per-monitor zm-next switch in the zm-api-owned `zmnext_monitor` table.
//!
//!   APP_PROFILE=test-db cargo test --test integration it_zmnext_monitor:: -- --include-ignored

use crate::common;

use std::sync::Arc;

use axum::http::StatusCode;
use common::fixtures::{insert_monitor, RowGuard};
use common::harness::{superuser_token, TestApp};
use common::test_db::{get_test_db, migrate_test_db};
use sea_orm::EntityTrait;
use zm_api::entity::zmnext_monitor;
use zm_api::repo;
use zm_api::server::state::AppState;

/// A monitor with no row runs on zmc; the switch can be set and cleared, and
/// the status endpoint reports it when `[zmnext].enabled` is on.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn switch_is_off_by_default_and_round_trips() {
    let db = get_test_db().await.expect("test database");
    migrate_test_db(&db).await;
    let mut state = AppState::for_test_with_db(db.clone());
    let mut config = (*state.config).clone();
    config.zmnext.enabled = true;
    state.config = Arc::new(config);
    let app = TestApp::from_state(state);

    let monitor = insert_monitor(&db, "zmnext_switch").await.unwrap();
    let _mon = RowGuard::monitor(monitor.id);
    let now = zm_api::util::time::utc_now();

    assert!(!repo::zmnext_monitor::is_enabled(&db, monitor.id).await);

    repo::zmnext_monitor::set_enabled(&db, monitor.id, true, now)
        .await
        .unwrap();
    assert!(repo::zmnext_monitor::is_enabled(&db, monitor.id).await);
    let status = app
        .get(
            &format!("/api/v3/monitors/{}/zmnext", monitor.id),
            &superuser_token(),
        )
        .await;
    assert_eq!(status.status(), StatusCode::OK, "{}", status.text());
    let body: serde_json::Value = status.json();
    assert_eq!(body["use_zmnext"], true);

    repo::zmnext_monitor::set_enabled(&db, monitor.id, false, now)
        .await
        .unwrap();
    assert!(!repo::zmnext_monitor::is_enabled(&db, monitor.id).await);

    let _ = zmnext_monitor::Entity::delete_by_id(monitor.id)
        .exec(&db)
        .await;
}
