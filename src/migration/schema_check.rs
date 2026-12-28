//! Is ZoneMinder's schema as new as this build expects (#147)?
//!
//! zm-api's queries name the columns of the latest ZoneMinder version it
//! mirrors. Back to [`MIN_ZM_VERSION`] it does without the few that an older
//! schema lacks (see `util::zm_schema`): it serves, but before
//! [`TAKEOVER_ZM_VERSION`] leaves the daemons to ZoneMinder.
//!
//! Before that the queries fail: every monitor read 500s, and in takeover
//! mode the supervisor can't list monitors, so capture stops. When the schema
//! is that far behind, zm-api refuses to serve, doesn't take over the daemons
//! and doesn't migrate ZoneMinder's tables by itself. The operator upgrades
//! ZoneMinder, whose own update brings the database along, or runs
//! `zm-api-db up` on a database already on the migration system.
//! `zm-api-db bridge` upgrades the database alone, for one that no older
//! ZoneMinder still uses.

use sea_orm::{DatabaseConnection, DbErr};
use sea_orm_migration::MigratorTrait;

use super::legacy_bridge::{chain::CUTOVER_ZM_VERSION, version_lt};
use super::stamp::BASELINE_VERSION;
use super::stamp::{detect_version, migration_recorded, table_exists};
use super::{is_mirror, Migrator};
use crate::util::zm_schema::MIN_ZM_VERSION;

/// The oldest ZoneMinder whose daemons zm-api takes over. Unlike
/// [`CUTOVER_ZM_VERSION`] it doesn't rise with every mirrored version: raise it
/// when supervising needs something newer.
pub const TAKEOVER_ZM_VERSION: &str = "1.39.62";

/// Where the database stands against this build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaState {
    /// Up to date, newer, or empty (the baseline creates it).
    Current,
    /// Older than the ZoneMinder version this build mirrors, and new enough to
    /// serve without what came later. ZoneMinder says it is at `at`.
    Older { at: String },
    /// Too old to serve, or part-way through zm-api's own migrations.
    Behind {
        /// `ZM_DYN_DB_VERSION`, or `None` when the database doesn't say.
        at: Option<String>,
        /// The ZoneMinder upgrade migrations still to run.
        pending: Vec<String>,
    },
}

impl SchemaState {
    pub fn is_older(&self) -> bool {
        matches!(self, SchemaState::Older { .. })
    }

    /// Whether zm-api may supervise this ZoneMinder's daemons.
    pub fn allows_takeover(&self) -> bool {
        match self {
            SchemaState::Current => true,
            SchemaState::Older { at } => !version_lt(at, TAKEOVER_ZM_VERSION),
            SchemaState::Behind { .. } => false,
        }
    }

    /// The message logged at startup and, when behind, returned with each 503.
    pub fn explain(&self) -> Option<String> {
        let (at, pending) = match self {
            SchemaState::Current => return None,
            SchemaState::Older { at } => {
                let takeover = if self.allows_takeover() {
                    String::new()
                } else {
                    format!(
                        ", and can't take over ZoneMinder's daemons, which needs \
                         {TAKEOVER_ZM_VERSION}"
                    )
                };
                return Some(format!(
                    "the ZoneMinder database is at {at}. zm-api works with it, without what \
                     ZoneMinder added up to {CUTOVER_ZM_VERSION}{takeover}. Upgrade ZoneMinder \
                     and restart zm-api for the rest"
                ));
            }
            SchemaState::Behind { at, pending } => (at, pending),
        };
        let at = at.as_deref().unwrap_or("an unknown version");
        let how = if pending.is_empty() {
            "upgrade ZoneMinder itself to that version or newer, which upgrades the database too. \
             `zm-api-db bridge` upgrades only the database, and an older ZoneMinder stops working \
             properly on it"
        } else {
            "run `zm-api-db up` to upgrade it"
        };
        Some(format!(
            "the ZoneMinder database is at {at}, older than the {MIN_ZM_VERSION} this zm-api \
             needs. To fix it, {how}. Then restart zm-api"
        ))
    }
}

/// The ZoneMinder mirrors among `pending` migration names (zm-api's own
/// tables are created at startup and never make a database "behind").
fn upstream_only(pending: impl IntoIterator<Item = String>) -> Vec<String> {
    pending.into_iter().filter(|n| is_mirror(n)).collect()
}

/// Whether a ZoneMinder version is older than the one this build mirrors.
fn older(version: &str) -> bool {
    version_lt(version, CUTOVER_ZM_VERSION)
}

/// Behind means ZoneMinder's schema is older than the mirrored version and
/// nothing has brought it forward:
///
/// - ZoneMinder's own version (`ZM_DYN_DB_VERSION`, else the layout) at or
///   past the mirrored one is current, whatever zm-api has recorded
///   (ZoneMinder upgraded by its own packages; startup records the
///   re-runnable mirrors).
/// - On the migration system, it is behind while ZoneMinder mirrors are
///   pending; once `up` has run them it is current, though the mirrors
///   leave `ZM_DYN_DB_VERSION` as it was.
/// - A schema whose ZoneMinder says it is at [`MIN_ZM_VERSION`] or later is
///   served as it is. One that doesn't say was made by zm-api's migrator, and
///   `up` brings it along.
/// - Off the migration system, anything older needs `bridge`.
pub async fn check(conn: &DatabaseConnection) -> Result<SchemaState, DbErr> {
    if !table_exists(conn, "Monitors").await? {
        return Ok(SchemaState::Current); // fresh: the baseline creates everything
    }
    let version = detect_version(conn).await?;
    if version.as_deref().is_some_and(|v| !older(v)) {
        return Ok(SchemaState::Current);
    }
    let served = version
        .clone()
        .filter(|v| !version_lt(v, MIN_ZM_VERSION))
        .map(|at| SchemaState::Older { at });
    if !migration_recorded(conn, BASELINE_VERSION).await? {
        return Ok(served.unwrap_or(SchemaState::Behind {
            at: version,
            pending: Vec::new(),
        }));
    }
    let pending = upstream_only(
        Migrator::get_pending_migrations(conn)
            .await?
            .iter()
            .map(|m| m.name().to_string()),
    );
    Ok(if pending.is_empty() {
        SchemaState::Current
    } else {
        served.unwrap_or(SchemaState::Behind {
            at: version,
            pending,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_zoneminder_mirrors_count_as_behind() {
        let names = ["m20260625_000001_create_event_synopsis", "zm_1_39_41"].map(String::from);
        assert_eq!(upstream_only(names), ["zm_1_39_41"]);
    }

    #[test]
    fn versions_below_the_mirrored_one_are_older() {
        assert!(older("1.39.22"));
        assert!(!older(CUTOVER_ZM_VERSION));
        assert!(!older("1.39.99"));
    }

    #[test]
    fn takeover_has_its_own_oldest_version() {
        let older = |at: &str| SchemaState::Older { at: at.into() };
        assert!(SchemaState::Current.allows_takeover());
        assert!(older(TAKEOVER_ZM_VERSION).allows_takeover());
        let m = older(TAKEOVER_ZM_VERSION).explain().unwrap();
        assert!(!m.contains("take over"), "{m}");
        assert!(!older("1.39.61").allows_takeover());
        let m = older("1.39.61").explain().unwrap();
        assert!(m.contains("needs 1.39.62"), "{m}");
        let behind = SchemaState::Behind {
            at: Some("1.39.62".into()),
            pending: vec![],
        };
        assert!(!behind.allows_takeover());
    }

    #[test]
    fn the_message_names_the_command() {
        let up = SchemaState::Behind {
            at: Some("1.39.22".into()),
            pending: vec!["zm_1_39_23".into()],
        };
        let m = up.explain().unwrap();
        assert!(m.contains("1.39.22") && m.contains("zm-api-db up"), "{m}");
        let bridge = SchemaState::Behind {
            at: None,
            pending: vec![],
        };
        let m = bridge.explain().unwrap();
        assert!(m.contains("upgrade ZoneMinder itself"), "{m}");
        assert!(m.contains("zm-api-db bridge"), "{m}");
        assert_eq!(SchemaState::Current.explain(), None);
    }
}
