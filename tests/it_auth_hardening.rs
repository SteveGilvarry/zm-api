//! What user accounts are given by default, and what becomes of their tokens
//! and links when they are switched off.
//!
//!   APP_PROFILE=test-db cargo test --test integration it_auth_hardening:: -- --include-ignored

use crate::common;

use axum::http::{Method, StatusCode};
use common::fixtures::{insert_monitor, insert_user_with_id, unique_name, RowGuard};
use common::harness::{superuser_token, TestApp};
use common::users::UserSpec;
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Set};
use serde_json::{json, Value};
use zm_api::entity::users;
use zm_api::util::media_url::{sign, MediaResource};
use zm_api::util::revocation::TokenRevocations;

async fn edit_row(app: &TestApp, uid: u32, edit: impl FnOnce(&mut users::ActiveModel)) {
    let row = users::Entity::find_by_id(uid)
        .one(&app.db)
        .await
        .unwrap()
        .expect("user row");
    let mut row = row.into_active_model();
    edit(&mut row);
    row.update(&app.db).await.expect("edit user row");
}

/// System View reads the server's configuration and logs. Nobody should get
/// it because an administrator left a field out.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_new_user_gets_no_system_access_unless_asked_for() {
    let app = TestApp::spawn().await;
    let body = json!({
        "username": unique_name("NoSystem"),
        "password": "a-real-users-password-1",
        "email": "nosystem@example.invalid",
    });
    let r = app
        .post_json("/api/v3/users", &superuser_token(), &body)
        .await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    let user = r.json::<Value>();
    let _u = RowGuard::user(user["id"].as_u64().unwrap() as u32);
    assert_eq!(user["system"], "None");
    assert_eq!(user["events"], "View");
}

/// `APIEnabled` keeps a user out of this API, their links included.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_media_link_stops_when_the_user_loses_api_access() {
    let app = TestApp::spawn().await;
    let monitor = insert_monitor(&app.db, "HardenMon").await.expect("monitor");
    let _m = RowGuard::monitor(monitor.id);
    let user = UserSpec::new(json!({"stream": "View", "monitors": "View"}))
        .login(&app)
        .await;
    let st = sign(
        MediaResource::Monitor(monitor.id),
        user.id,
        std::time::Duration::from_secs(600),
    );
    let path = format!(
        "/api/v3/monitors/{}/snapshot?st={}",
        monitor.id,
        urlencoding::encode(&st)
    );
    let status = || async { app.request(Method::GET, &path).send().await.status() };
    assert_ne!(status().await, StatusCode::UNAUTHORIZED);

    edit_row(&app, user.id, |u| u.api_enabled = Set(0)).await;
    assert_eq!(status().await, StatusCode::UNAUTHORIZED);
}

/// Lowering the floor would bring logged-out tokens back to life. Undoing a
/// lockout set in the future is fine: it stops at now.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_token_floor_never_drops_below_what_was_revoked() {
    const UID: u32 = 990_781;
    let app = TestApp::spawn().await;
    insert_user_with_id(&app.db, UID, "FloorUser")
        .await
        .expect("user");
    let _u = RowGuard::user(UID);
    let now = zm_api::util::time::unix_now() as u64;
    let put = |floor: u64| {
        let app = &app;
        async move {
            let r = app
                .put_json(
                    &format!("/api/v3/users/{UID}"),
                    &superuser_token(),
                    &json!({ "token_min_expiry": floor }),
                )
                .await;
            assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
            users::Entity::find_by_id(UID)
                .one(&app.db)
                .await
                .unwrap()
                .unwrap()
                .token_min_expiry
        }
    };

    edit_row(&app, UID, |u| u.token_min_expiry = Set(now - 60)).await;
    assert_eq!(put(0).await, now - 60);
    // A lockout, then its end.
    assert_eq!(put(now + 86_400).await, now + 86_400);
    let lifted = put(0).await;
    assert!((now..now + 60).contains(&lifted), "{lifted}");
}

/// What every server reads to learn of accounts changed elsewhere: another
/// server, or ZoneMinder's own user page, which only changes the row.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn accounts_disabled_or_deleted_elsewhere_are_noticed() {
    const DISABLED: u32 = 990_782;
    const NO_API: u32 = 990_783;
    const GONE: u32 = 990_784;
    const FINE: u32 = 990_785;
    let app = TestApp::spawn().await;
    let mut guards = Vec::new();
    for uid in [DISABLED, NO_API, FINE] {
        insert_user_with_id(&app.db, uid, &format!("Elsewhere{uid}"))
            .await
            .expect("user");
        guards.push(RowGuard::user(uid));
        edit_row(&app, uid, |u| {
            u.enabled = Set(u8::from(uid != DISABLED));
            u.api_enabled = Set(u8::from(uid != NO_API));
        })
        .await;
    }
    let revocations = TokenRevocations::default();
    zm_api::service::auth::read_accounts(&app.db, &revocations)
        .await
        .unwrap();
    let issued = zm_api::util::time::unix_now() - 60;
    assert!(revocations.is_revoked(DISABLED, issued));
    assert!(revocations.is_revoked(NO_API, issued));
    assert!(revocations.is_revoked(GONE, issued));
    assert!(!revocations.is_revoked(FINE, issued));
}
