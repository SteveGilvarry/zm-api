//! The columns ZoneMinder 1.39.45-62 added or widened, through the API:
//! monitors' go2rtc backchannel, ONVIF event tags, CPU affinity and frame-rate
//! limit, zones' object box, filters that tag their events, object-class
//! aliases, and the wider user language.
//!
//! Requires the test database at 1.39.62:
//!   APP_PROFILE=test-db cargo nextest run --test it_zm_1_39_57_fields --run-ignored all

use crate::common;

use axum::http::StatusCode;
use common::fixtures::{insert_monitor, unique_name, RowGuard};
use common::harness::{superuser_token, TestApp};
use serde_json::json;

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn monitor_flags_round_trip() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let m = insert_monitor(&app.db, "Flags").await.unwrap();
    let _m = RowGuard::monitor(m.id);
    let path = format!("/api/v3/monitors/{}", m.id);
    let got: serde_json::Value = app.get(&path, &token).await.json();
    let monitor = got.get("monitor").unwrap_or(&got);
    assert_eq!(
        monitor["go2rtc_disable_back_channel"], 1,
        "ZoneMinder's default: {got}"
    );
    assert_eq!(monitor["onvif_event_tags"], 0);

    let r = app
        .patch_json(
            &path,
            &token,
            &json!({ "go2rtc_disable_back_channel": 0, "onvif_event_tags": 1 }),
        )
        .await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    let row = zm_api::repo::monitors::find_by_id(&app.db, m.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (row.go2_rtc_disable_back_channel, row.onvif_event_tags),
        (0, 1)
    );

    let r = app
        .patch_json(&path, &token, &json!({ "onvif_event_tags": 2 }))
        .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{}", r.text());
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn cpu_affinity_and_slow_frame_rates_round_trip() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let m = insert_monitor(&app.db, "Affinity").await.unwrap();
    let _m = RowGuard::monitor(m.id);
    let path = format!("/api/v3/monitors/{}", m.id);
    let got: serde_json::Value = app.get(&path, &token).await.json();
    let monitor = got.get("monitor").unwrap_or(&got);
    assert_eq!(monitor["cpu_affinity"], 0, "off by default: {got}");

    // One frame a minute was rounded to 0.02 before 1.39.58.
    let r = app
        .patch_json(
            &path,
            &token,
            &json!({ "cpu_affinity": 1, "max_fps": 0.017 }),
        )
        .await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    let got: serde_json::Value = app.get(&path, &token).await.json();
    let monitor = got.get("monitor").unwrap_or(&got);
    assert_eq!(monitor["cpu_affinity"], 1);
    assert_eq!(monitor["max_fps"], 0.017);

    let r = app
        .patch_json(&path, &token, &json!({ "cpu_affinity": 2 }))
        .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{}", r.text());
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn zone_object_box_is_checked_and_clearable() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let m = insert_monitor(&app.db, "ObjBox").await.unwrap();
    let _m = RowGuard::monitor(m.id);
    let base = format!("/api/v3/monitors/{}/zones", m.id);
    let zone = json!({ "name": unique_name("Z"), "type": "Active", "units": "Percent",
                       "coords": "0.00,0.00 50.00,0.00 50.00,50.00 0.00,50.00",
                       "object_coords": "10,20 30.5,40.25" });
    let r = app.post_json(&base, &token, &zone).await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    let created: serde_json::Value = r.json();
    assert_eq!(created["object_coords"], "10,20 30.5,40.25");
    let id = created["id"].as_u64().unwrap() as u32;
    let _z = RowGuard::zone(id);

    let one = format!("/api/v3/zones/{id}");
    let r = app
        .put_json(&one, &token, &json!({ "object_coords": "10,20" }))
        .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{}", r.text());
    let r = app
        .put_json(&one, &token, &json!({ "object_coords": null }))
        .await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    assert!(r.json::<serde_json::Value>()["object_coords"].is_null());
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_tagging_filter_must_name_a_tag_that_exists() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let tag: serde_json::Value = app
        .post_json(
            "/api/v3/tags",
            &token,
            &json!({ "name": unique_name("AutoTag") }),
        )
        .await
        .json();
    let tag_id = tag["id"].as_u64().unwrap();
    let _t = RowGuard::new(format!("Tags#{tag_id}"), move |db| async move {
        let _ = zm_api::repo::tags::delete_by_id(&db, tag_id).await;
    });
    let filter = |tag: u64| {
        json!({ "name": unique_name("Tagger"), "query_json": "{\"terms\":[]}",
                "auto_tag": 1, "auto_tag_id": tag })
    };
    let r = app
        .post_json("/api/v3/filters", &token, &filter(999_999_999))
        .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{}", r.text());
    let r = app
        .post_json("/api/v3/filters", &token, &filter(tag_id))
        .await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    let created: serde_json::Value = r.json();
    let _f = RowGuard::filter(created["id"].as_u64().unwrap() as u32);
    assert_eq!(
        (created["auto_tag"].clone(), created["auto_tag_id"].clone()),
        (json!(1), json!(tag_id))
    );
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn camera_classes_carry_aliases() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    // The seeded starter aliases (camera_classes.sql).
    let classes: serde_json::Value = app
        .get("/api/v3/ai/object-classes?page_size=1000", &token)
        .await
        .json();
    let items = classes.get("items").unwrap_or(&classes);
    let person = items
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["class_name"] == "person")
        .unwrap_or_else(|| panic!("no person class in {classes}"));
    assert_eq!(
        person["aliases"],
        "People,PeopleDetect,Human,HumanShapeDetect"
    );

    let id = person["id"].as_u64().unwrap();
    let path = format!("/api/v3/ai/object-classes/{id}");
    let r = app
        .patch_json(&path, &token, &json!({ "aliases": "Is People" }))
        .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{}", r.text());
}
