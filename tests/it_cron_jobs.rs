//! ZoneMinder 1.39.43's scheduled tasks (`/api/v3/cron-jobs`): System-gated
//! CRUD, schedules and commands checked as ZoneMinder checks them, and
//! `ZM_ALLOWED_COMMANDS`. The crontab itself is only written when zm-api runs
//! as ZoneMinder's web user, which a test run never does, so every change
//! reports it as skipped and no crontab is touched.
//!
//! Requires the test database:
//!   APP_PROFILE=test-db cargo nextest run --test it_cron_jobs --run-ignored all

use crate::common;

use axum::http::StatusCode;
use common::fixtures::{unique_name, RowGuard};
use common::harness::{superuser_token, token_with, TestApp};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde_json::json;
use zm_api::util::authz::{Level, UserPermissions};

fn guard(id: u64) -> RowGuard {
    RowGuard::new(format!("CronJobs#{id}"), move |db| async move {
        let _ = zm_api::entity::cron_jobs::Entity::delete_by_id(id as u32)
            .exec(&db)
            .await;
    })
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn cron_jobs_round_trip_and_skip_a_crontab_that_is_not_theirs() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    let name = unique_name("Nightly");

    let r = app
        .post_json(
            "/api/v3/cron-jobs",
            &token,
            &json!({ "name": name, "schedule": "0 3 * * *",
                     "command": " /usr/local/bin/backup.sh --full " }),
        )
        .await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    let saved: serde_json::Value = r.json();
    let id = saved["job"]["id"].as_u64().unwrap();
    let _g = guard(id);
    assert_eq!(
        saved["job"]["command"], "/usr/local/bin/backup.sh --full",
        "trimmed"
    );
    assert_eq!(saved["job"]["enabled"], true);
    assert!(saved["job"]["server_id"].is_null());
    assert_eq!(saved["crontab"]["state"], "skipped", "{saved}");

    let got: serde_json::Value = app
        .get(&format!("/api/v3/cron-jobs/{id}"), &token)
        .await
        .json();
    assert_eq!(got["name"], name);
    let list: serde_json::Value = app.get("/api/v3/cron-jobs", &token).await.json();
    assert!(list.as_array().unwrap().iter().any(|j| j["id"] == id));

    let r = app
        .patch_json(
            &format!("/api/v3/cron-jobs/{id}"),
            &token,
            &json!({ "schedule": "*/15 * * * *", "enabled": false }),
        )
        .await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    let patched: serde_json::Value = r.json();
    assert_eq!(patched["job"]["schedule"], "*/15 * * * *");
    assert_eq!(patched["job"]["enabled"], false);

    let r = app
        .post_json("/api/v3/cron-jobs/crontab", &token, &json!({}))
        .await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    assert_eq!(r.json::<serde_json::Value>()["state"], "skipped");

    let r = app.delete(&format!("/api/v3/cron-jobs/{id}"), &token).await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    let r = app.get(&format!("/api/v3/cron-jobs/{id}"), &token).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn schedules_and_commands_are_checked_before_they_reach_a_crontab() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    for bad in [
        json!({ "schedule": "hourly", "command": "/bin/true" }),
        json!({ "schedule": "0 3 * * *\n* * * * * id", "command": "/bin/true" }),
        json!({ "schedule": "0 3 * * *", "command": "date +%F" }),
        json!({ "schedule": "0 3 * * *", "command": "echo hi\n* * * * * id" }),
        json!({ "schedule": "0 3 * * *", "command": "/bin/true", "server_id": 999_999 }),
    ] {
        let r = app.post_json("/api/v3/cron-jobs", &token, &bad).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{bad}: {}", r.text());
    }
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn cron_jobs_need_system_permissions() {
    let app = TestApp::spawn().await;
    let viewer = token_with(UserPermissions {
        system: Level::View,
        ..Default::default()
    });
    let r = app.get("/api/v3/cron-jobs", &viewer).await;
    assert_eq!(r.status(), StatusCode::OK, "{}", r.text());
    let r = app
        .post_json(
            "/api/v3/cron-jobs",
            &viewer,
            &json!({ "schedule": "0 3 * * *", "command": "/bin/true" }),
        )
        .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN, "{}", r.text());
    let nobody = token_with(UserPermissions {
        monitors: Level::Edit,
        ..Default::default()
    });
    let r = app.get("/api/v3/cron-jobs", &nobody).await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN, "{}", r.text());
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn the_allowed_commands_list_is_enforced() {
    let app = TestApp::spawn().await;
    let token = superuser_token();
    use zm_api::entity::config;
    let before = config::Entity::find()
        .filter(config::Column::Name.eq("ZM_ALLOWED_COMMANDS"))
        .one(&app.db)
        .await
        .unwrap()
        .map(|c| c.value);
    let set =
        |v: &str| format!("UPDATE Config SET Value = '{v}' WHERE Name = 'ZM_ALLOWED_COMMANDS'");
    let restore = before.clone().unwrap_or_default();
    let _restore = RowGuard::new("ZM_ALLOWED_COMMANDS", move |db| async move {
        let _ = db
            .execute_unprepared(&format!(
                "UPDATE Config SET Value = '{restore}' WHERE Name = 'ZM_ALLOWED_COMMANDS'"
            ))
            .await;
    });
    if before.is_none() {
        // A database from before 1.39.57 has no such row: nothing to enforce.
        return;
    }
    // /bin/true stays allowed: the other tests here run alongside this one
    // and expect their /bin/true cases to fail on something else.
    app.db
        .execute_unprepared(&set("/usr/local/bin/backup.sh,/bin/true"))
        .await
        .unwrap();

    let refused = [
        "/usr/bin/other",
        "/usr/local/bin/backup.sh; rm -rf /tmp/x",
        "/usr/local/bin/backup.sh $(id)",
    ];
    for command in refused {
        let r = app
            .post_json(
                "/api/v3/cron-jobs",
                &token,
                &json!({ "schedule": "0 3 * * *", "command": command }),
            )
            .await;
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "{command}: {}", r.text());
        assert!(
            r.text().contains("/usr/local/bin/backup.sh"),
            "names what is allowed"
        );
    }
    let r = app
        .post_json(
            "/api/v3/cron-jobs",
            &token,
            &json!({ "schedule": "0 3 * * *", "command": "/usr/local/bin/backup.sh --full" }),
        )
        .await;
    assert_eq!(r.status(), StatusCode::CREATED, "{}", r.text());
    let _g = guard(r.json::<serde_json::Value>()["job"]["id"].as_u64().unwrap());
}
