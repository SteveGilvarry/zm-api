//! A database of a test's own (#241).
//!
//! Integration tests share one database and the tests in a binary run in
//! parallel. Most only touch rows they made, but some act on the whole
//! database: the media job runner takes every queued job, and maintenance
//! and retention passes sweep every event. Two such tests interfere.
//!
//! [`IsolatedDb::create`] makes a fresh database with ZoneMinder's schema (as
//! `scripts/setup-ci-db.sh` loads it) and drops it when the handle goes. It
//! needs `TEST_DATABASE_ADMIN_URL`, a server URL with rights to create
//! databases (CI sets root's). Without it the test uses the shared database
//! and takes turns with the other isolated tests in its binary, so they still
//! can't collide.
#![allow(dead_code)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use sea_orm::{Database, DatabaseConnection};

use super::test_db::get_test_db;

/// `create` with its `source` lines inlined from `sources`.
fn inlined(create: &Path, sources: &Path) -> String {
    let create = std::fs::read_to_string(create).expect("zm_create.sql.in");
    let mut out = String::with_capacity(create.len() * 2);
    for line in create.lines() {
        if let Some(rest) = line.strip_prefix("source @PKGDATADIR@/db/") {
            let file = rest.trim().trim_end_matches(';');
            out.push_str(&std::fs::read_to_string(sources.join(file)).expect(file));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// ZoneMinder's own updates after `1.39.<after>`, up to `1.39.<to>`. A
/// statement goes before each: a file can end in a comment, and MySQL 8.4's
/// client then takes a `DELIMITER` that follows for SQL.
fn updates(after: u32, to: u32) -> String {
    let legacy = Path::new(env!("CARGO_MANIFEST_DIR")).join("db/legacy");
    (after + 1..=to)
        .filter_map(|n| {
            std::fs::read_to_string(legacy.join(format!("zm_update-1.39.{n}.sql"))).ok()
        })
        .map(|sql| format!("\nSELECT 1;\n{sql}"))
        .collect()
}

/// What `zmupdate.pl` records once a schema is at `1.39.<patch>`.
fn version_sql(patch: u32) -> String {
    format!(
        "UPDATE Config SET Value = '1.39.{patch}' \
         WHERE Name IN ('ZM_DYN_DB_VERSION', 'ZM_DYN_CURR_VERSION');\n"
    )
}

/// The schema the test database gets, with `name` as its database name:
/// `zm_create.sql.in` with its `source` lines inlined from `db/`, then the
/// Config rows when `db/zm_config.sql` exists. With `patch`, the schema of
/// ZoneMinder `1.39.<patch>` instead: the 1.39.1 one with ZoneMinder's updates
/// up to there.
fn schema_sql(name: &str, patch: Option<u32>) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = match patch {
        None => inlined(&root.join("zm_create.sql.in"), &root.join("db")),
        Some(patch) => {
            let base = root.join("db/baseline-1.39.1");
            inlined(&base.join("zm_create.sql.in"), &base) + &updates(1, patch)
        }
    };
    if let Ok(config) = std::fs::read_to_string(root.join("db/zm_config.sql")) {
        out.push_str(&config);
    }
    if let Some(patch) = patch {
        out.push_str(&version_sql(patch));
    }
    out.replace("@ZM_DB_NAME@", name)
        .replace("@ZM_MYSQL_ENGINE@", "InnoDB")
        .replace("@PKGDATADIR@", ".")
}

/// Run `sql` through the mysql client against the server in `url`.
fn mysql(url: &url::Url, sql: &str) {
    let client = ["mariadb", "mysql"]
        .into_iter()
        .find(|c| Command::new(c).arg("--version").output().is_ok())
        .expect("a mysql or mariadb client");
    let mut child = Command::new(client)
        .arg(format!("-h{}", url.host_str().unwrap_or("127.0.0.1")))
        .arg(format!("-P{}", url.port().unwrap_or(3306)))
        .arg(format!("-u{}", url.username()))
        .arg(format!(
            "-p{}",
            urlencoding::decode(url.password().unwrap_or("")).unwrap()
        ))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the mysql client");
    use std::io::Write;
    // The client stops reading at the first error, so a failed write only says
    // that there was one. What it was is on stderr.
    let sent = child.stdin.take().unwrap().write_all(sql.as_bytes());
    let out = child.wait_with_output().expect("mysql client");
    let errors: Vec<_> = String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter(|l| l.starts_with("ERROR") && !l.contains("ERROR 1304"))
        .map(str::to_string)
        .collect();
    assert!(
        errors.is_empty() && sent.is_ok(),
        "loading the test schema: {sent:?} {errors:?} {}",
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(500)
            .collect::<String>()
    );
}

/// A test's own database, dropped with the handle.
pub struct IsolatedDb {
    url: String,
    admin: Option<(url::Url, String)>,
    _turn: Option<tokio::sync::MutexGuard<'static, ()>>,
}

/// Isolated tests take turns on the shared database when they can't have
/// their own.
static SHARED_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl IsolatedDb {
    pub async fn create() -> Self {
        Self::build(None).await
    }

    /// A database as ZoneMinder `1.39.<patch>` has it. Always the test's own,
    /// so it needs `TEST_DATABASE_ADMIN_URL`.
    pub async fn create_at(patch: u32) -> Self {
        assert!(
            std::env::var("TEST_DATABASE_ADMIN_URL").is_ok(),
            "an older schema needs TEST_DATABASE_ADMIN_URL"
        );
        Self::build(Some(patch)).await
    }

    /// Upgrade it from `1.39.<from>` to `1.39.<to>` as ZoneMinder does.
    pub async fn upgrade(&self, from: u32, to: u32) {
        let (admin, name) = self.admin.clone().expect("a database of the test's own");
        let sql = format!("USE `{name}`;\n{}{}", updates(from, to), version_sql(to));
        tokio::task::spawn_blocking(move || mysql(&admin, &sql))
            .await
            .unwrap();
    }

    async fn build(patch: Option<u32>) -> Self {
        let Ok(admin) = std::env::var("TEST_DATABASE_ADMIN_URL") else {
            let turn = SHARED_TURN.lock().await;
            let url = std::env::var("TEST_DATABASE_URL")
                .or_else(|_| std::env::var("DATABASE_URL"))
                .unwrap_or_else(|_| "mysql://zmuser:zmpass@127.0.0.1:3307/zm_test".into());
            return Self {
                url,
                admin: None,
                _turn: Some(turn),
            };
        };
        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "zm_test_iso_{}_{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        let admin = url::Url::parse(&admin).expect("TEST_DATABASE_ADMIN_URL");
        let sql = format!(
            "DROP DATABASE IF EXISTS `{name}`; CREATE DATABASE `{name}`;\n{}",
            schema_sql(&name, patch)
        );
        let load = admin.clone();
        tokio::task::spawn_blocking(move || mysql(&load, &sql))
            .await
            .unwrap();
        let mut url = admin.clone();
        url.set_path(&format!("/{name}"));
        Self {
            url: url.to_string(),
            admin: Some((admin, name)),
            _turn: None,
        }
    }

    /// A new connection to this database, with the session options zm-api's
    /// own URL carries.
    pub async fn connect(&self) -> DatabaseConnection {
        if self.admin.is_none() {
            return get_test_db().await.expect("shared test database");
        }
        let sep = if self.url.contains('?') { '&' } else { '?' };
        Database::connect(format!("{}{sep}timezone=SYSTEM", self.url))
            .await
            .expect("connect to the isolated test database")
    }
}

impl Drop for IsolatedDb {
    fn drop(&mut self) {
        if let Some((admin, name)) = self.admin.take() {
            mysql(&admin, &format!("DROP DATABASE IF EXISTS `{name}`;"));
        }
    }
}
