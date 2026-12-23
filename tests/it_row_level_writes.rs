//! A user limited to some monitors can't reach the others by the side doors:
//! notifications, event data, monitor actions, tags, snapshots, and a camera
//! path that is a file on the server.
//!
//!   APP_PROFILE=test-db cargo test --test integration it_row_level_writes:: -- --include-ignored

use crate::common;

use axum::http::{Method, StatusCode};
use common::fixtures::{insert_monitor, unique_name, RowGuard};
use common::harness::{superuser_token, TestApp, TestResponse};
use common::users::{RealUser, UserSpec};
use rust_decimal::Decimal;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use serde_json::{json, Value};
use zm_api::entity::{events, events_tags, monitors, snapshots, snapshots_events, tags};

/// Monitor and event `mine` the user may edit; `other` they can't see.
struct Site {
    app: TestApp,
    user: RealUser,
    mine: u32,
    other: u32,
    my_event: u64,
    other_event: u64,
    _guards: Vec<RowGuard>,
}

async fn site(levels: Value) -> Site {
    let app = TestApp::spawn().await;
    let mut guards = Vec::new();
    let mut ids = Vec::new();
    for label in ["SideMine", "SideOther"] {
        let m = insert_monitor(&app.db, label).await.expect("monitor");
        guards.push(RowGuard::monitor(m.id));
        let event = events::ActiveModel {
            monitor_id: Set(m.id),
            state_id: Set(1),
            name: Set(unique_name(label)),
            length: Set(Decimal::new(10, 0)),
            ..Default::default()
        }
        .insert(&app.db)
        .await
        .expect("event")
        .id;
        guards.push(RowGuard::new(
            format!("Events#{event}"),
            move |db| async move {
                let _ = events::Entity::delete_by_id(event).exec(&db).await;
            },
        ));
        ids.push((m.id, event));
    }
    let [(mine, my_event), (other, other_event)] = [ids[0], ids[1]];
    let user = UserSpec::new(levels)
        .monitor(mine, "Edit")
        .monitor(other, "None")
        .login(&app)
        .await;
    Site {
        app,
        user,
        mine,
        other,
        my_event,
        other_event,
        _guards: guards,
    }
}

impl Site {
    async fn send(&self, method: Method, path: &str, body: Value) -> TestResponse {
        self.app
            .request(method, path)
            .bearer(&self.user.token)
            .json(&body)
            .send()
            .await
    }
}

/// An empty monitor list means every monitor to whatever sends the pushes.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_push_registration_covers_only_visible_monitors() {
    let s = site(json!({ "monitors": "None" })).await;
    let register = |token: &'static str, list: Option<String>| {
        let mut body = json!({ "token": unique_name(token), "platform": "android" });
        if let Some(list) = list {
            body["monitor_list"] = json!(list);
        }
        s.send(Method::POST, "/api/v3/notifications", body)
    };

    let r = register("other", Some(format!("{},{}", s.mine, s.other))).await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{}", r.text());

    for (token, list) in [
        ("omitted", None),
        ("empty", Some(String::new())),
        ("commas", Some(" , ".to_string())),
        ("mine", Some(s.mine.to_string())),
    ] {
        let r = register(token, list).await;
        assert_eq!(r.status(), StatusCode::CREATED, "{token}: {}", r.text());
        let row: Value = r.json();
        assert_eq!(row["monitor_list"], json!(s.mine.to_string()), "{token}");

        let path = format!("/api/v3/notifications/{}", row["id"]);
        let r = s
            .send(Method::PATCH, &path, json!({ "monitor_list": null }))
            .await;
        assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
        assert_eq!(r.json::<Value>()["monitor_list"], json!(s.mine.to_string()));
        let r = s
            .send(
                Method::PATCH,
                &path,
                json!({ "monitor_list": s.other.to_string() }),
            )
            .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{}", r.text());
    }

    // Somebody who can see nothing is told about nothing.
    let nobody = UserSpec::new(json!({})).login(&s.app).await;
    let r = s
        .app
        .post_json(
            "/api/v3/notifications",
            &nobody.token,
            &json!({ "token": unique_name("nobody"), "platform": "web" }),
        )
        .await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    assert_eq!(r.json::<Value>()["monitor_list"], "0");
}

/// Naming a monitor of one's own used to be enough to write to any event.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn event_data_belongs_to_the_events_own_monitor() {
    let s = site(json!({ "monitors": "None", "events": "Edit" })).await;
    let _rows = {
        let ids = [s.my_event, s.other_event];
        RowGuard::new("Event_Data", move |db| async move {
            use zm_api::entity::event_data as ed;
            let _ = ed::Entity::delete_many()
                .filter(ed::Column::EventId.is_in(ids))
                .exec(&db)
                .await;
        })
    };
    let create = |event: u64, monitor: u32| {
        s.send(
            Method::POST,
            "/api/v3/event-data",
            json!({ "event_id": event, "monitor_id": monitor, "data": "{}" }),
        )
    };
    let r = create(s.other_event, s.mine).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND, "{}", r.text());

    let r = create(s.my_event, s.mine).await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    // The event says which monitor, whatever the request says.
    let r = create(s.my_event, s.other).await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    assert_eq!(r.json::<Value>()["monitor_id"], s.mine);
}

/// An action makes one camera work another's lights or speaker. Running one
/// by hand needs Control, and so must having an event do it.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn setting_up_a_monitor_action_needs_control() {
    let app = TestApp::spawn().await;
    let admin = superuser_token();
    let control: Value = app
        .post_json(
            "/api/v3/controls",
            &admin,
            &json!({ "name": unique_name("SideCtl"), "can_light": 1 }),
        )
        .await
        .json();
    let control_id = control["id"].as_u64().unwrap() as u32;
    let _c = RowGuard::control(control_id);
    let lamp = insert_monitor(&app.db, "SideLamp").await.unwrap();
    let _l = RowGuard::monitor(lamp.id);
    let mut am: monitors::ActiveModel = lamp.clone().into();
    am.controllable = Set(1);
    am.control_id = Set(Some(control_id));
    am.update(&app.db).await.unwrap();
    let base = format!("/api/v3/monitors/{}/actions", lamp.id);
    let body = json!({ "action_type": "LightOn", "target_monitor_id": lamp.id });

    let without = UserSpec::new(json!({ "monitors": "Edit" }))
        .login(&app)
        .await;
    let with = UserSpec::new(json!({ "monitors": "Edit", "control": "View" }))
        .login(&app)
        .await;
    let r = app.post_json(&base, &without.token, &body).await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN, "{}", r.text());
    let r = app.post_json(&base, &with.token, &body).await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());

    let one = format!("{base}/{}", r.json::<Value>()["id"]);
    let change = json!({ "action_type": "LightOff" });
    let r = app.patch_json(&one, &without.token, &change).await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN, "{}", r.text());
    let r = app.patch_json(&one, &with.token, &change).await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
}

/// Renaming or deleting a tag changes it on every event that has it.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_tag_on_a_hidden_event_cannot_be_changed() {
    let s = site(json!({ "monitors": "None", "events": "Edit" })).await;
    let mut ids = Vec::new();
    let mut guards = Vec::new();
    for (label, event) in [
        ("TagMine", Some(s.my_event)),
        ("TagOther", Some(s.other_event)),
        ("TagUnused", None),
    ] {
        let id = tags::ActiveModel {
            name: Set(unique_name(label)),
            ..Default::default()
        }
        .insert(&s.app.db)
        .await
        .expect("tag")
        .id;
        guards.push(RowGuard::new(format!("Tags#{id}"), move |db| async move {
            let _ = tags::Entity::delete_by_id(id).exec(&db).await;
        }));
        if let Some(event) = event {
            events_tags::Entity::insert(events_tags::ActiveModel {
                tag_id: Set(id),
                event_id: Set(event),
                assigned_date: Set(Some(zm_api::util::utc_to_timestamp(jiff::Timestamp::now()))),
                assigned_by: Set(None),
            })
            .exec_without_returning(&s.app.db)
            .await
            .expect("link");
        }
        ids.push(id);
    }
    for (id, allowed) in [(ids[0], true), (ids[1], false), (ids[2], true)] {
        let path = format!("/api/v3/tags/{id}");
        let rename = json!({ "name": unique_name(&format!("Ren{id}")) });
        let r = s.send(Method::PATCH, &path, rename).await;
        let expect = if allowed {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(r.status(), expect, "{id}: {}", r.text());
        let r = s.app.delete(&path, &s.user.token).await;
        let expect = if allowed {
            StatusCode::NO_CONTENT
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(r.status(), expect, "{id}: {}", r.text());
    }
}

/// A snapshot is of the events in it.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_snapshot_follows_its_events() {
    let s = site(json!({ "monitors": "None", "snapshots": "Edit" })).await;
    let mut ids = Vec::new();
    let mut guards = Vec::new();
    for linked in [
        vec![s.my_event],
        vec![s.my_event, s.other_event],
        vec![s.other_event],
        vec![],
    ] {
        let id = snapshots::ActiveModel {
            name: Set(Some(unique_name("SideSnap"))),
            ..Default::default()
        }
        .insert(&s.app.db)
        .await
        .expect("snapshot")
        .id;
        guards.push(RowGuard::new(
            format!("Snapshots#{id}"),
            move |db| async move {
                let _ = snapshots_events::Entity::delete_many()
                    .filter(snapshots_events::Column::SnapshotId.eq(id))
                    .exec(&db)
                    .await;
                let _ = snapshots::Entity::delete_by_id(id).exec(&db).await;
            },
        ));
        for event in linked {
            snapshots_events::ActiveModel {
                snapshot_id: Set(id),
                event_id: Set(event),
                ..Default::default()
            }
            .insert(&s.app.db)
            .await
            .expect("link");
        }
        ids.push(id);
    }
    let r = s
        .app
        .get("/api/v3/snapshots?page_size=1000", &s.user.token)
        .await;
    let listed: Vec<u32> = r.json::<Value>()["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|i| i["id"].as_u64().map(|id| id as u32))
        .filter(|id| ids.contains(id))
        .collect();
    assert_eq!(listed, [ids[0], ids[1], ids[3]]);

    use StatusCode as S;
    for (id, get, change, delete) in [
        (ids[0], S::OK, S::OK, S::NO_CONTENT),
        (ids[1], S::OK, S::FORBIDDEN, S::FORBIDDEN),
        (ids[2], S::NOT_FOUND, S::NOT_FOUND, S::NOT_FOUND),
        (ids[3], S::OK, S::OK, S::NO_CONTENT),
    ] {
        let path = format!("/api/v3/snapshots/{id}");
        assert_eq!(s.app.get(&path, &s.user.token).await.status(), get, "{id}");
        let r = s
            .send(Method::PATCH, &path, json!({ "description": "x" }))
            .await;
        assert_eq!(r.status(), change, "{id}: {}", r.text());
        let r = s.app.delete(&path, &s.user.token).await;
        assert_eq!(r.status(), delete, "{id}: {}", r.text());
    }
}

/// With a file path for a camera, a user limited to one monitor could play
/// another's recordings.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_limited_user_cannot_point_a_monitor_at_a_file() {
    let s = site(json!({ "monitors": "None" })).await;
    let path = format!("/api/v3/monitors/{}", s.mine);
    let set = |body: Value| s.send(Method::PATCH, &path, body);
    let file = "/var/cache/zoneminder/events/2/video.mp4";
    let forbidden = StatusCode::FORBIDDEN;

    for body in [
        json!({ "type": "Ffmpeg", "path": file }),
        json!({ "type": "File", "path": file }),
        json!({ "type": "Ffmpeg", "second_path": file }),
    ] {
        let r = set(body.clone()).await;
        assert_eq!(r.status(), forbidden, "{body}: {}", r.text());
    }
    // A Remote monitor's path is on the camera.
    let r = set(json!({ "type": "Remote", "path": "/video.cgi" })).await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    // Until the type changes under it.
    let r = set(json!({ "type": "Ffmpeg" })).await;
    assert_eq!(r.status(), forbidden, "{}", r.text());
    let r = set(json!({ "type": "Ffmpeg", "path": "rtsp://10.0.0.5/live" })).await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());

    // An administrator may, and then the user can save the form as it is.
    let r = s
        .app
        .patch_json(&path, &superuser_token(), &json!({ "path": file }))
        .await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    let r = set(json!({ "name": unique_name("Same"), "path": file })).await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
}
