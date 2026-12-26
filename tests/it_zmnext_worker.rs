//! The pipeline a supervised zm-next worker is started with, against the test
//! database and a stand-in `zm-core` that keeps each pipeline it is given.
//!
//!   APP_PROFILE=test-db cargo test --test integration it_zmnext_worker:: -- --include-ignored

use crate::common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::fixtures::{insert_monitor, RowGuard};
use common::harness::{superuser_token, TestApp};
use common::test_db::{get_test_db, migrate_test_db};
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, Set};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zm_api::configure::zmnext::ZmNextConfig;
use zm_api::daemon::DaemonManager;
use zm_api::entity::{monitors, zmnext_monitor};
use zm_api::server::state::AppState;
use zm_api::streaming::source::protocol::build_control_message;
use zm_api::streaming::source::SourceRouter;

struct Rig {
    db: DatabaseConnection,
    dir: tempfile::TempDir,
    app: TestApp,
    manager: Arc<DaemonManager>,
    monitor: u32,
    _guard: RowGuard,
}

impl Rig {
    async fn new(label: &str, tune: impl FnOnce(&mut ZmNextConfig)) -> Self {
        let db = get_test_db().await.expect("test database");
        migrate_test_db(&db).await;
        let monitor = insert_monitor(&db, label).await.unwrap().id;
        let guard = RowGuard::monitor(monitor);
        monitors::ActiveModel {
            id: Set(monitor),
            path: Set(Some("rtsp://camera.invalid/main".into())),
            width: Set(1000),
            height: Set(500),
            ..Default::default()
        }
        .update(&db)
        .await
        .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("zm-core");
        std::fs::write(
            &bin,
            format!(
                "#!/bin/sh\n[ \"$1\" = --help ] && exit 0\ncd '{}'\necho $$ > pid\ncat > new\n\
                 mv new run$(ls | grep -c '^run').json\nexec sleep 60\n",
                dir.path().display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut state = AppState::for_test_with_db(db.clone());
        let mut config = (*state.config).clone();
        config.zmnext.enabled = true;
        config.zmnext.worker.binary = bin.to_string_lossy().into_owned();
        config.zmnext.secrets.key_file = dir.path().join("key");
        config.streaming.zoneminder.socks_path = dir.path().to_string_lossy().into_owned();
        tune(&mut config.zmnext);
        let mut manager =
            DaemonManager::with_database(config.daemon.clone(), None, Arc::new(db.clone()));
        manager.set_zmnext(
            config.zmnext.clone(),
            config.streaming.zoneminder.socks_path.clone(),
            Default::default(),
        );
        let manager = Arc::new(manager);
        state.source_router = Some(Arc::new(SourceRouter::from_zoneminder_config(
            config.streaming.zoneminder.clone(),
        )));
        state.daemon_manager = Some(manager.clone());
        state.config = Arc::new(config);
        Rig {
            db,
            dir,
            app: TestApp::from_state(state),
            manager,
            monitor,
            _guard: guard,
        }
    }

    async fn send(&self, method: Method, path: &str, body: Value) -> Value {
        let resp = self
            .app
            .request(method, &format!("/api/v3{path}"))
            .bearer(&superuser_token())
            .json(&body)
            .send()
            .await;
        assert!(resp.status().is_success(), "{path}: {}", resp.text());
        resp.json()
    }

    async fn enable(&self) -> Value {
        let resp = self
            .app
            .post_json(
                &format!("/api/v3/monitors/{}/zmnext", self.monitor),
                &superuser_token(),
                &json!({}),
            )
            .await;
        assert_eq!(resp.status(), StatusCode::OK, "{}", resp.text());
        resp.json()
    }

    async fn add_zone(&self, kind: &str, coords: &str) -> u64 {
        let zone = self
            .send(
                Method::POST,
                &format!("/monitors/{}/zones", self.monitor),
                json!({"name": kind, "type": kind, "units": "Percent", "num_coords": 4,
                       "coords": coords}),
            )
            .await;
        zone["id"].as_u64().unwrap_or_else(|| panic!("{zone}"))
    }

    /// The pipeline the worker was given on its `n`th start, counting from 0.
    async fn pipeline(&self, n: usize) -> Value {
        for _ in 0..100 {
            if let Some(p) = given(self.dir.path(), n) {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the worker was not started {} times", n + 1);
    }

    async fn finish(self) {
        let _ = self.manager.stop_monitor(self.monitor).await;
        let _ = zm_api::repo::monitor_pipeline::delete_by_monitor(&self.db, self.monitor).await;
        let _ = zmnext_monitor::Entity::delete_by_id(self.monitor)
            .exec(&self.db)
            .await;
    }
}

fn given(dir: &Path, n: usize) -> Option<Value> {
    let text = std::fs::read_to_string(dir.join(format!("run{n}.json"))).ok()?;
    Some(serde_json::from_str(&text).unwrap())
}

fn detector(pipeline: &Value) -> &Value {
    let detect = &pipeline["plugins"][0]["children"][0];
    assert_eq!(detect["kind"], "decode_detect", "{pipeline}");
    detect
}

/// Enabling stores no graph: the monitor runs the pipeline made from its row
/// and zones, so later changes to those keep applying.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn enabling_a_monitor_keeps_its_zones() {
    let rig = Rig::new("worker_enable", |_| {}).await;
    rig.add_zone("Active", "0,0 50,0 50,50 0,50").await;
    let resp = rig.enable().await;
    assert_eq!(resp["stored"], false, "{resp}");
    assert_eq!(resp["graph"]["plugins"][0]["kind"], "decode_detect");
    let row = zm_api::repo::monitor_pipeline::find_by_monitor(&rig.db, rig.monitor)
        .await
        .unwrap();
    assert!(row.is_none(), "nothing was stored");

    let pipeline = rig.pipeline(0).await;
    let zones = &detector(&pipeline)["cfg"]["zones"];
    assert_eq!(
        zones[0]["points"],
        json!([[0, 0], [50, 0], [50, 50], [0, 50]])
    );
    rig.finish().await;
}

/// Switching back to zmc stops the worker; two processes would otherwise hold
/// the camera and both record it.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn switching_back_stops_the_worker() {
    let rig = Rig::new("worker_back", |_| {}).await;
    rig.enable().await;
    rig.pipeline(0).await;
    let status = rig
        .app
        .get(
            &format!("/api/v3/monitors/{}/zmnext", rig.monitor),
            &superuser_token(),
        )
        .await;
    let body: Value = status.json();
    assert_eq!(body["worker"]["state"], "running", "{body}");

    let pid = std::fs::read_to_string(rig.dir.path().join("pid")).unwrap();
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(alive());
    rig.send(
        Method::DELETE,
        &format!("/monitors/{}/zmnext", rig.monitor),
        json!({}),
    )
    .await;
    assert!(!alive(), "the worker still runs");
    rig.finish().await;
}

/// A zone added, moved or deleted reaches the running worker, several edits
/// at once with one restart. A stopped monitor stays stopped.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn zone_edits_reach_the_running_worker() {
    let rig = Rig::new("worker_zones", |_| {}).await;
    rig.enable().await;
    let first = rig.pipeline(0).await;
    assert!(detector(&first)["cfg"].get("zones").is_none());

    let zone = rig.add_zone("Active", "0,0 50,0 50,50 0,50").await;
    rig.add_zone("Inactive", "0,0 10,0 10,10 0,10").await;
    let second = rig.pipeline(1).await;
    let zones = detector(&second)["cfg"]["zones"].as_array().unwrap();
    assert_eq!(zones.len(), 2, "both edits in one restart: {zones:?}");
    assert_eq!(zones[1]["type"], "Inactive");

    rig.send(
        Method::PUT,
        &format!("/zones/{zone}"),
        json!({"coords": "0,0 90,0 90,90 0,90"}),
    )
    .await;
    let third = rig.pipeline(2).await;
    assert_eq!(
        detector(&third)["cfg"]["zones"][0]["points"][2],
        json!([90, 90])
    );

    rig.manager.stop_monitor(rig.monitor).await.unwrap();
    rig.add_zone("Active", "0,0 5,0 5,5 0,5").await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(given(rig.dir.path(), 3).is_none(), "a stopped monitor ran");
    rig.finish().await;
}

/// A pipeline changed in place is the one a restart brings back.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_restart_keeps_a_pipeline_changed_in_place() {
    let rig = Rig::new("worker_configure", |_| {}).await;
    rig.enable().await;
    rig.pipeline(0).await;
    let sock = rig.dir.path().join(format!("stream_{}.sock", rig.monitor));
    let listener = tokio::net::UnixListener::bind(sock).unwrap();
    let configured = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count = configured.clone();
    let socket = tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let hello = json!({
                "protocol": {"canonical": 1, "control": 1}, "zm_next": {"version": "0.1.0"},
                "state": "running", "plugins": [{"kind": "motion_pixel_diff"}], "control_peer": true,
            });
            let hello = build_control_message(0x14, 0, hello.to_string().as_bytes());
            stream.write_all(&hello).await.unwrap();
            let mut head = [0u8; 24];
            while stream.read_exact(&mut head).await.is_ok() {
                let len = u32::from_le_bytes(head[0..4].try_into().unwrap()) as usize - 20;
                let mut body = vec![0u8; len];
                stream.read_exact(&mut body).await.unwrap();
                let cmd: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                if cmd["cmd"].is_null() {
                    continue; // the subscription
                }
                if cmd["cmd"] == "configure" {
                    count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
                let resp = json!({"request_id": cmd["request_id"], "ok": true, "message": "",
                                  "data": "{}"});
                let resp = build_control_message(0x12, 1, resp.to_string().as_bytes());
                stream.write_all(&resp).await.unwrap();
            }
        }
    });
    rig.send(
        Method::PUT,
        &format!("/monitors/{}/pipeline", rig.monitor),
        json!({"plugins": [{"id": "mine", "kind": "motion_pixel_diff"}]}),
    )
    .await;
    assert_eq!(
        configured.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "applied in place"
    );
    assert!(given(rig.dir.path(), 1).is_none(), "without a restart");

    // What the supervisor does after a crash: start it again as it was.
    rig.manager
        .restart_daemon(&format!("zm-core --monitor-id {}", rig.monitor), &[])
        .await
        .unwrap();
    let again = rig.pipeline(1).await;
    assert_eq!(again["plugins"][0]["children"][0]["id"], "mine", "{again}");
    socket.abort();
    rig.finish().await;
}

/// No detections is better than no recording.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_camera_is_captured_without_the_shared_inference_daemon() {
    // for_test_with_db's bin_path holds no zm-infer.
    let rig = Rig::new("worker_infer", |c| c.share_inference.enabled = true).await;
    rig.enable().await;
    let pipeline = rig.pipeline(0).await;
    let endpoint = detector(&pipeline)["cfg"]["infer_endpoint"].as_str();
    assert!(endpoint.is_some_and(|e| e.ends_with("zm_infer_gpu0.sock")));
    rig.finish().await;
}

/// Register a model; gone again when the guard drops.
async fn register_model(rig: &Rig, name: &str, path: &str) -> RowGuard {
    let model = rig
        .send(
            Method::POST,
            "/ai/models",
            json!({ "name": name, "model_path": path, "framework": "ONNX", "enabled": 1 }),
        )
        .await;
    let id = model["id"].as_u64().unwrap() as u32;
    RowGuard::new(format!("AI_Models#{id}"), move |db| async move {
        let _ = zm_api::entity::ai_models::Entity::delete_by_id(id)
            .exec(&db)
            .await;
    })
}

/// A graph names a registered model. The worker gets its file, the API never
/// says where that is, and a path is refused.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_graph_loads_registered_models_only() {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().canonicalize().unwrap();
    std::fs::write(models.join("pose.onnx"), "").unwrap();
    let models_dir = models.clone();
    let rig = Rig::new("worker_models", move |c| {
        c.pipeline.models_dir = Some(models_dir);
    })
    .await;
    let good = common::fixtures::unique_name("pose");
    let outside = common::fixtures::unique_name("outside");
    let _good = register_model(&rig, &good, "pose.onnx").await;
    let _outside = register_model(&rig, &outside, "/etc/hosts").await;
    let graph = |model: Value| {
        json!({ "plugins": [ { "id": "d", "kind": "decode_detect", "cfg": {}, "children": [
            { "id": "p", "kind": "detect_pose", "cfg": { "model_path": model } } ] } ] })
    };
    let path = format!("/monitors/{}/pipeline", rig.monitor);

    let file = models.join("pose.onnx");
    for bad in [
        json!("/etc/hosts"),
        json!(file),
        json!({ "$model": "nobody" }),
        json!({ "$model": outside }),
    ] {
        let resp = rig
            .app
            .request(Method::PUT, &format!("/api/v3{path}"))
            .bearer(&superuser_token())
            .json(&graph(bad.clone()))
            .send()
            .await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{bad}");
        assert!(!resp.text().contains("/etc/hosts"), "{}", resp.text());
        let check = rig
            .send(
                Method::POST,
                &format!("{path}/validate"),
                graph(bad.clone()),
            )
            .await;
        assert_eq!(check["valid"], false, "{bad}: {check}");
    }

    let named = graph(json!({ "$model": good }));
    let check = rig
        .send(Method::POST, &format!("{path}/validate"), named.clone())
        .await;
    assert_eq!(check["valid"], true, "{check}");
    let saved = rig.send(Method::PUT, &path, named.clone()).await;
    assert_eq!(saved["graph"], named, "names, not paths");

    rig.enable().await;
    let pipeline = rig.pipeline(0).await;
    let detect = detector(&pipeline);
    assert_eq!(detect["children"][0]["cfg"]["model_path"], json!(file));
    // It named no model, so it has the configured one.
    assert_eq!(
        detect["cfg"]["model_path"],
        "/var/lib/zm-api/models/yolo26n.onnx"
    );
    rig.finish().await;
}

/// Graphs saved while a model was a path: one the server knows still runs, and
/// is returned by name; any other gives way to the default pipeline.
#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn old_graphs_with_model_paths_run_only_known_models() {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().canonicalize().unwrap();
    std::fs::write(models.join("pose.onnx"), "").unwrap();
    let file = models.join("pose.onnx");
    let models_dir = models.clone();
    let rig = Rig::new("worker_old_models", move |c| {
        c.pipeline.models_dir = Some(models_dir);
    })
    .await;
    let name = common::fixtures::unique_name("old_pose");
    let _model = register_model(&rig, &name, file.to_str().unwrap()).await;
    let store = |model: &str| {
        let graph = json!({ "plugins": [ { "id": "d", "kind": "decode_detect", "cfg": {},
            "children": [ { "id": "p", "kind": "detect_pose", "cfg": { "model_path": model } } ]
        } ] });
        zm_api::repo::monitor_pipeline::upsert(
            &rig.db,
            rig.monitor,
            graph.to_string(),
            1,
            jiff::civil::date(2026, 1, 1).at(0, 0, 0, 0),
        )
    };

    store(file.to_str().unwrap()).await.unwrap();
    let got = rig.enable().await;
    let pose = &got["graph"]["plugins"][0]["children"][0];
    assert_eq!(pose["cfg"]["model_path"], json!({ "$model": name }));
    let pipeline = rig.pipeline(0).await;
    let pose = &detector(&pipeline)["children"][0];
    assert_eq!(pose["cfg"]["model_path"], json!(file));

    store("/etc/hosts").await.unwrap();
    rig.enable().await;
    let pipeline = rig.pipeline(1).await;
    assert!(!pipeline.to_string().contains("/etc/hosts"), "{pipeline}");
    detector(&pipeline);
    rig.finish().await;
}
