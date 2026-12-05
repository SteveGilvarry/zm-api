//! Integration tests for the Servers API — happy-path plus error paths.
//!
//! Requires the test database — run with:
//!   APP_PROFILE=test-db cargo test --test it_servers -- --include-ignored

use crate::common;

use axum::http::StatusCode;
use common::assertions::{assert_error, assert_status};
use common::fixtures::{unique_name, RowGuard};
use common::harness::{superuser_token, TestApp};
use sea_orm::{ActiveModelTrait, Set};
use serde_json::json;
use zm_api::dto::response::{PaginatedServersResponse, ServerResponse};
use zm_api::entity::sea_orm_active_enums::Status;

/// Insert a `Servers` row directly and return its id.
async fn insert_server(db: &sea_orm::DatabaseConnection, label: &str) -> u32 {
    zm_api::entity::servers::ActiveModel {
        name: Set(unique_name(label)),
        status: Set(Status::Unknown),
        zmstats: Set(0),
        zmaudit: Set(0),
        zmtrigger: Set(0),
        zmeventnotification: Set(0),
        ..Default::default()
    }
    .insert(db)
    .await
    .expect("insert server fixture")
    .id
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn list_servers_returns_inserted_row() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let id = insert_server(&app.db, "SrvList").await;
    let _guard = RowGuard::server(id);

    let resp = app
        .get("/api/v3/servers?page=1&page_size=1000", &token)
        .await;
    assert_status(&resp, StatusCode::OK);
    let body: PaginatedServersResponse = resp.json();
    assert!(
        body.items.iter().any(|s| s.id == id),
        "servers list should contain the fixture row"
    );
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn get_server_returns_the_row() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let id = insert_server(&app.db, "SrvGet").await;
    let _guard = RowGuard::server(id);

    let resp = app.get(&format!("/api/v3/servers/{id}"), &token).await;
    assert_status(&resp, StatusCode::OK);
    let body: ServerResponse = resp.json();
    assert_eq!(body.id, id);
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn get_missing_server_is_not_found() {
    let app = TestApp::spawn().await;
    let token = superuser_token();

    let resp = app.get("/api/v3/servers/999000111", &token).await;
    assert_error(&resp, StatusCode::NOT_FOUND, "MESSAGE_NOT_FOUND_ERROR");
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn create_then_delete_server_round_trips() {
    let app = TestApp::spawn().await;
    let token = superuser_token();

    let body = json!({
        "name": unique_name("SrvRoundTrip"),
        "hostname": "127.0.0.1",
        "port": 9000,
        "status": "Unknown",
    });
    let create = app.post_json("/api/v3/servers", &token, &body).await;
    assert!(
        create.status().is_success(),
        "create should succeed; body: {}",
        create.text()
    );
    let created: ServerResponse = create.json();
    let _guard = RowGuard::server(created.id);

    let delete = app
        .delete(&format!("/api/v3/servers/{}", created.id), &token)
        .await;
    assert!(
        delete.status().is_success(),
        "delete should succeed; got {}",
        delete.status()
    );

    let get = app
        .get(&format!("/api/v3/servers/{}", created.id), &token)
        .await;
    assert_eq!(get.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn create_server_with_invalid_body_is_rejected() {
    let app = TestApp::spawn().await;
    let token = superuser_token();

    // Missing the required `name` field.
    let resp = app
        .post_json("/api/v3/servers", &token, &json!({ "hostname": "x" }))
        .await;
    assert!(
        resp.status().is_client_error(),
        "malformed create body should be a 4xx, got {}; body: {}",
        resp.status(),
        resp.text()
    );
}

/// Create and update carry the configuration columns, `null` clears a
/// nullable one, and responses count the monitors on each server (GH #25).
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn servers_create_and_update_carry_the_full_row() {
    let app = TestApp::spawn().await;
    let token = superuser_token();

    let create = app
        .post_json(
            "/api/v3/servers",
            &token,
            &json!({
                "name": unique_name("SrvFull"), "hostname": "zm2.local", "port": 443,
                "protocol": "https", "path_to_index": "/zm/index.php",
                "path_to_zms": "/zm/cgi-bin/nph-zms", "path_to_api": "/zm/api",
                "zmstats": true, "zmaudit": false, "zmtrigger": true, "zmeventnotification": false,
                "latitude": -33.8688, "longitude": 151.2093
            }),
        )
        .await;
    assert_eq!(create.status(), StatusCode::CREATED, "{}", create.text());
    let s: serde_json::Value = create.json();
    let id = s["id"].as_u64().unwrap() as u32;
    let _guard = RowGuard::server(id);
    assert_eq!(s["protocol"], "https");
    assert_eq!(s["path_to_zms"], "/zm/cgi-bin/nph-zms");
    assert_eq!(s["zmstats"], 1);
    assert_eq!(s["zmaudit"], 0);
    assert_eq!(s["zmtrigger"], 1);
    assert_eq!(s["latitude"], -33.8688);
    assert_eq!(s["monitor_count"], 0);

    // A monitor on this server shows up in the count.
    let monitor = common::fixtures::insert_monitor(&app.db, "SrvCount")
        .await
        .unwrap();
    let _mon = RowGuard::monitor(monitor.id);
    let mut m: zm_api::entity::monitors::ActiveModel = monitor.into();
    m.server_id = Set(Some(id));
    m.update(&app.db).await.unwrap();

    let patch = app
        .patch_json(
            &format!("/api/v3/servers/{id}"),
            &token,
            &json!({"path_to_api": "/api", "zmaudit": true, "latitude": null, "hostname": null}),
        )
        .await;
    assert_eq!(patch.status(), StatusCode::OK, "{}", patch.text());
    let s: serde_json::Value = patch.json();
    assert_eq!(s["path_to_api"], "/api");
    assert_eq!(s["zmaudit"], 1);
    assert!(s["latitude"].is_null(), "null clears: {s}");
    assert!(s["hostname"].is_null());
    assert_eq!(s["longitude"], 151.2093, "fields not sent are unchanged");
    assert_eq!(s["protocol"], "https");
    assert_eq!(s["monitor_count"], 1);

    let listed: PaginatedServersResponse = app.get("/api/v3/servers", &token).await.json();
    let row = listed.items.iter().find(|r| r.id == id).expect("listed");
    assert_eq!(row.monitor_count, 1);

    for (body, why) in [
        (json!({"latitude": 91.0}), "latitude is -90..90"),
        (json!({"longitude": -180.5}), "longitude is -180..180"),
        (json!({"protocol": "x".repeat(300)}), "length cap"),
    ] {
        let resp = app
            .patch_json(&format!("/api/v3/servers/{id}"), &token, &body)
            .await;
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "{why}: {}",
            resp.text()
        );
    }
}
