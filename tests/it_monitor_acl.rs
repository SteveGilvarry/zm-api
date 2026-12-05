//! Integration tests for row-level monitor ACLs.
//!
//! A user with `Monitors_Permissions` rows sees only the monitors they are
//! granted; a user with no rows is unrestricted (default-allow).
//!
//! Requires the test database — run with:
//!   APP_PROFILE=test-db cargo test --test it_monitor_acl -- --include-ignored

use crate::common;

use axum::http::{Method, StatusCode};
use common::fixtures::{
    cleanup_monitor_permissions, grant_monitor_permission, insert_monitor, insert_user_with_id,
    RowGuard,
};
use common::harness::{superuser_token, token_for, TestApp};
use zm_api::entity::sea_orm_active_enums::Permission;
use zm_api::util::authz::UserPermissions;

/// User ids unlikely to collide with real ZoneMinder users. Each test uses a
/// distinct id so the suite is safe to run concurrently; rows are cleaned up
/// by id after each test.
const ACL_TEST_UID: u32 = 990_001;
const ACL_TEST_UID_EVENTS: u32 = 990_002;
const ACL_TEST_UID_PLAYBACK: u32 = 990_003;

/// Guard the `Monitors_Permissions` rows owned by a test user. `RowGuard`'s
/// typed constructors delete by primary key; these rows are keyed by user id,
/// so this wraps the by-user cleanup in a panic-safe guard.
fn monitor_permissions_guard(user_id: u32) -> RowGuard {
    RowGuard::new(
        format!("Monitors_Permissions(user={user_id})"),
        move |db| async move {
            let _ = cleanup_monitor_permissions(&db, user_id).await;
        },
    )
}

/// Guard an `Events` row by id.
fn event_guard(id: u64) -> RowGuard {
    RowGuard::new(format!("Events#{id}"), move |db| async move {
        use sea_orm::EntityTrait;
        let _ = zm_api::entity::events::Entity::delete_by_id(id)
            .exec(&db)
            .await;
    })
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn restricted_user_sees_only_permitted_monitors() {
    let app = TestApp::spawn().await;

    let monitor_a = insert_monitor(&app.db, "AclVisible")
        .await
        .expect("insert monitor A");
    let _mon_a = RowGuard::monitor(monitor_a.id);
    let monitor_b = insert_monitor(&app.db, "AclHidden")
        .await
        .expect("insert monitor B");
    let _mon_b = RowGuard::monitor(monitor_b.id);
    let monitor_c = insert_monitor(&app.db, "AclUnlisted")
        .await
        .expect("insert monitor C");
    let _mon_c = RowGuard::monitor(monitor_c.id);

    // The permission row's `UserId` FK requires the user to exist first.
    insert_user_with_id(&app.db, ACL_TEST_UID, "AclUser")
        .await
        .expect("insert acl user");
    let _user = RowGuard::user(ACL_TEST_UID);

    // The user is granted View on A and denied B.
    grant_monitor_permission(&app.db, monitor_a.id, ACL_TEST_UID, Permission::View)
        .await
        .expect("grant permission");
    // ZoneMinder shows a monitor no row names at the base level, so hiding
    // one takes an explicit None row.
    grant_monitor_permission(&app.db, monitor_b.id, ACL_TEST_UID, Permission::None)
        .await
        .expect("deny permission");
    // Declared last so it drops first: the permission rows reference both the
    // user and monitor, so they must be removed before those parents.
    let _perms = monitor_permissions_guard(ACL_TEST_UID);

    // Feature-level RBAC is satisfied (superuser perms); the row-level ACL is
    // driven entirely by the token's user id.
    let token = token_for(ACL_TEST_UID, UserPermissions::superuser());

    // List: only monitor A is visible.
    let list = app
        .get("/api/v3/monitors?page=1&page_size=1000", &token)
        .await;
    assert_eq!(list.status(), StatusCode::OK);
    let body = list.text();
    assert!(
        body.contains(&monitor_a.name),
        "permitted monitor should be listed"
    );
    assert!(
        !body.contains(&monitor_b.name),
        "monitor outside the ACL scope must not be listed"
    );
    // No row names C: it takes the user's Monitors level, as in ZoneMinder (#203).
    assert!(
        body.contains(&monitor_c.name),
        "a monitor no row names follows the base level"
    );

    // Item: the permitted monitor is reachable.
    let permitted = app
        .get(&format!("/api/v3/monitors/{}", monitor_a.id), &token)
        .await;
    assert_eq!(permitted.status(), StatusCode::OK);

    // Item: the hidden monitor 404s (not 403 — its existence is not revealed).
    let hidden = app
        .get(&format!("/api/v3/monitors/{}", monitor_b.id), &token)
        .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);

    // A write to the hidden monitor is also a 404.
    let write_hidden = app
        .request(
            Method::DELETE,
            &format!("/api/v3/monitors/{}", monitor_b.id),
        )
        .bearer(&token)
        .send()
        .await;
    assert_eq!(write_hidden.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn unrestricted_user_sees_all_monitors() {
    let app = TestApp::spawn().await;

    let monitor_a = insert_monitor(&app.db, "AclAll1")
        .await
        .expect("insert monitor A");
    let _mon_a = RowGuard::monitor(monitor_a.id);
    let monitor_b = insert_monitor(&app.db, "AclAll2")
        .await
        .expect("insert monitor B");
    let _mon_b = RowGuard::monitor(monitor_b.id);

    // `superuser_token()` carries user id 0, which has no `Monitors_Permissions`
    // rows — default-allow, so both monitors are visible.
    let token = superuser_token();

    let list = app
        .get("/api/v3/monitors?page=1&page_size=1000", &token)
        .await;
    assert_eq!(list.status(), StatusCode::OK);
    let body = list.text();
    assert!(body.contains(&monitor_a.name));
    assert!(body.contains(&monitor_b.name));
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn events_of_hidden_monitors_are_filtered() {
    use common::fixtures::unique_name;
    use sea_orm::{ActiveModelTrait, Set};

    let app = TestApp::spawn().await;

    let visible = insert_monitor(&app.db, "AclEvtVisible")
        .await
        .expect("insert visible monitor");
    let _mon_visible = RowGuard::monitor(visible.id);
    let hidden = insert_monitor(&app.db, "AclEvtHidden")
        .await
        .expect("insert hidden monitor");
    let _mon_hidden = RowGuard::monitor(hidden.id);

    // One event per monitor.
    let visible_event = zm_api::entity::events::ActiveModel {
        monitor_id: Set(visible.id),
        state_id: Set(1),
        name: Set(unique_name("AclEvtVisible")),
        ..Default::default()
    }
    .insert(&app.db)
    .await
    .expect("insert visible event");
    let _evt_visible = event_guard(visible_event.id);
    let hidden_event = zm_api::entity::events::ActiveModel {
        monitor_id: Set(hidden.id),
        state_id: Set(1),
        name: Set(unique_name("AclEvtHidden")),
        ..Default::default()
    }
    .insert(&app.db)
    .await
    .expect("insert hidden event");
    let _evt_hidden = event_guard(hidden_event.id);

    insert_user_with_id(&app.db, ACL_TEST_UID_EVENTS, "AclEvtUser")
        .await
        .expect("insert acl user");
    let _user = RowGuard::user(ACL_TEST_UID_EVENTS);
    grant_monitor_permission(&app.db, visible.id, ACL_TEST_UID_EVENTS, Permission::View)
        .await
        .expect("grant permission");
    // ZoneMinder shows a monitor no row names at the base level, so hiding
    // one takes an explicit None row.
    grant_monitor_permission(&app.db, hidden.id, ACL_TEST_UID_EVENTS, Permission::None)
        .await
        .expect("deny permission");
    let _perms = monitor_permissions_guard(ACL_TEST_UID_EVENTS);
    let token = token_for(ACL_TEST_UID_EVENTS, UserPermissions::superuser());

    let list = app
        .get("/api/v3/events?page=1&page_size=1000", &token)
        .await;
    assert_eq!(list.status(), StatusCode::OK);
    let body = list.text();
    assert!(
        body.contains(&visible_event.name),
        "event of a permitted monitor should be listed"
    );
    assert!(
        !body.contains(&hidden_event.name),
        "event of a hidden monitor must not be listed"
    );

    // Direct access to the hidden monitor's event 404s.
    let hidden_get = app
        .get(&format!("/api/v3/events/{}", hidden_event.id), &token)
        .await;
    assert_eq!(hidden_get.status(), StatusCode::NOT_FOUND);
}

/// REVIEW_FIXES_PLAN §1.3: the event *playback* endpoints (video, info,
/// thumbnail, HLS-VOD) must apply the same row-level ACL as the JSON events
/// API. Before the fix these resolved events by id with no scope check, so a
/// monitor-restricted user could stream any event's media by guessing its id.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn playback_of_hidden_monitor_events_is_blocked() {
    use common::fixtures::unique_name;
    use sea_orm::{ActiveModelTrait, Set};

    let app = TestApp::spawn().await;

    let visible = insert_monitor(&app.db, "AclPbVisible")
        .await
        .expect("insert visible monitor");
    let _mon_visible = RowGuard::monitor(visible.id);
    let hidden = insert_monitor(&app.db, "AclPbHidden")
        .await
        .expect("insert hidden monitor");
    let _mon_hidden = RowGuard::monitor(hidden.id);

    // In-progress events (EndDateTime NULL): `/info` short-circuits to a 200
    // before touching any media file, so a permitted event is observably
    // *allowed* without needing real recordings on disk.
    let visible_event = zm_api::entity::events::ActiveModel {
        monitor_id: Set(visible.id),
        state_id: Set(1),
        name: Set(unique_name("AclPbVisible")),
        ..Default::default()
    }
    .insert(&app.db)
    .await
    .expect("insert visible event");
    let _evt_visible = event_guard(visible_event.id);
    let hidden_event = zm_api::entity::events::ActiveModel {
        monitor_id: Set(hidden.id),
        state_id: Set(1),
        name: Set(unique_name("AclPbHidden")),
        ..Default::default()
    }
    .insert(&app.db)
    .await
    .expect("insert hidden event");
    let _evt_hidden = event_guard(hidden_event.id);

    insert_user_with_id(&app.db, ACL_TEST_UID_PLAYBACK, "AclPbUser")
        .await
        .expect("insert acl user");
    let _user = RowGuard::user(ACL_TEST_UID_PLAYBACK);
    grant_monitor_permission(&app.db, visible.id, ACL_TEST_UID_PLAYBACK, Permission::View)
        .await
        .expect("grant permission");
    // ZoneMinder shows a monitor no row names at the base level, so hiding
    // one takes an explicit None row.
    grant_monitor_permission(&app.db, hidden.id, ACL_TEST_UID_PLAYBACK, Permission::None)
        .await
        .expect("deny permission");
    let _perms = monitor_permissions_guard(ACL_TEST_UID_PLAYBACK);
    let token = token_for(ACL_TEST_UID_PLAYBACK, UserPermissions::superuser());

    // Permitted event: `/info` is reachable (200, in-progress metadata).
    let visible_info = app
        .get(&format!("/api/v3/events/{}/info", visible_event.id), &token)
        .await;
    assert_eq!(
        visible_info.status(),
        StatusCode::OK,
        "permitted event playback info should be reachable"
    );

    // Hidden event: every playback surface 404s (existence is not revealed).
    for path in [
        format!("/api/v3/events/{}/info", hidden_event.id),
        format!("/api/v3/events/{}/video", hidden_event.id),
        format!("/api/v3/events/{}/thumbnail", hidden_event.id),
        format!("/api/v3/events/{}/stream/playlist.m3u8", hidden_event.id),
    ] {
        let resp = app.get(&path, &token).await;
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "playback of a hidden monitor's event must 404: {path}"
        );
    }
}
