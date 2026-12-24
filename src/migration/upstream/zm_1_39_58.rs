//! Mirrors `db/legacy/zm_update-1.39.58.sql`, which brings upgraded databases
//! in line with `zm_create.sql.in`:
//!
//! - `Zones.MonitorId` cascades when its monitor is deleted. Databases created
//!   by an old release have plain foreign keys, sometimes more than one, under
//!   names that differ between installs. If zones are left whose monitor is
//!   gone, the key can't be added, so upstream leaves it alone and so does this.
//! - `EventId` in the `Events_Hour` … `Events_Archived` tables is bigint, as
//!   `Events.Id` is.
//! - `Monitors.MaxFPS` widens to decimal(6,3), on every database.
//!
//! The first two are already true of a schema this crate creates, so they only
//! concern MySQL.

use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The foreign keys on `Zones.MonitorId`: (name, whether it cascades).
async fn zone_monitor_keys(m: &SchemaManager<'_>) -> Result<Vec<(String, bool)>, DbErr> {
    m.get_connection()
        .query_all_raw(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT CAST(k.CONSTRAINT_NAME AS CHAR) AS name, \
             CAST(r.DELETE_RULE AS CHAR) AS delete_rule \
             FROM information_schema.KEY_COLUMN_USAGE k \
             JOIN information_schema.REFERENTIAL_CONSTRAINTS r \
             ON r.CONSTRAINT_SCHEMA = k.TABLE_SCHEMA AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME \
             AND r.TABLE_NAME = k.TABLE_NAME \
             WHERE k.TABLE_SCHEMA = DATABASE() AND k.TABLE_NAME = 'Zones' \
             AND k.COLUMN_NAME = 'MonitorId' AND k.REFERENCED_TABLE_NAME = 'Monitors'",
        ))
        .await?
        .into_iter()
        .map(|r| {
            let rule: String = r.try_get("", "delete_rule")?;
            Ok((r.try_get("", "name")?, rule == "CASCADE"))
        })
        .collect()
}

/// The change `Zones` needs, or `None` when its key already cascades alone.
fn cascade_zones(keys: &[(String, bool)], orphans: i64) -> Result<Option<String>, String> {
    let has_cascade = keys.iter().any(|(_, cascades)| *cascades);
    let mut changes: Vec<String> = keys
        .iter()
        .filter(|(_, cascades)| !cascades)
        .map(|(name, _)| format!("DROP FOREIGN KEY `{}`", name.replace('`', "``")))
        .collect();
    if !has_cascade {
        if orphans > 0 {
            return Err(format!(
                "Zones.MonitorId foreign key not changed: {orphans} zones belong to a monitor \
                 that no longer exists. Delete them and add FOREIGN KEY (MonitorId) REFERENCES \
                 Monitors (Id) ON DELETE CASCADE to Zones by hand"
            ));
        }
        changes.push(
            "ADD FOREIGN KEY (`MonitorId`) REFERENCES `Monitors` (`Id`) ON DELETE CASCADE".into(),
        );
    }
    Ok((!changes.is_empty()).then(|| format!("ALTER TABLE `Zones` {}", changes.join(", "))))
}

/// Whether a column type is a decimal at least as wide as decimal(6,3), or
/// not a decimal at all, which upstream leaves alone.
fn holds_6_3(column_type: &str) -> bool {
    let Some(args) = column_type
        .strip_prefix("decimal(")
        .and_then(|rest| rest.split(')').next())
    else {
        return true;
    };
    let mut sizes = args
        .split(',')
        .map(|n| n.trim().parse::<u32>().unwrap_or(0));
    let (precision, scale) = (sizes.next().unwrap_or(0), sizes.next().unwrap_or(0));
    precision >= 6 && scale >= 3
}

async fn orphan_zones(m: &SchemaManager<'_>) -> Result<i64, DbErr> {
    m.get_connection()
        .query_one_raw(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT COUNT(*) AS n FROM `Zones` z \
             WHERE NOT EXISTS (SELECT 1 FROM `Monitors` m WHERE m.Id = z.MonitorId)",
        ))
        .await?
        .map_or(Ok(0), |r| r.try_get("", "n"))
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        if backend(m) == DatabaseBackend::MySql {
            let keys = zone_monitor_keys(m).await?;
            match cascade_zones(&keys, orphan_zones(m).await?) {
                Ok(Some(sql)) => run_raw(m, &sql).await?,
                Ok(None) => {}
                Err(why) => tracing::warn!("{why}"),
            }
            for table in [
                "Events_Hour",
                "Events_Day",
                "Events_Week",
                "Events_Month",
                "Events_Archived",
            ] {
                if column_data_type(m, table, "EventId").await?.as_deref() == Some("int") {
                    run_raw(
                        m,
                        &format!("ALTER TABLE `{table}` MODIFY `EventId` BIGINT unsigned NOT NULL"),
                    )
                    .await?;
                }
            }
        }
        // Only ever widened: a MySQL install may already have a wider column.
        let wide_enough = mysql_column_type(m, "Monitors", "MaxFPS")
            .await?
            .is_some_and(|t| holds_6_3(&t));
        if !wide_enough {
            modify_column(
                m,
                "Monitors",
                ColumnDef::new(c("MaxFPS"))
                    .decimal_len(6, 3)
                    .null()
                    .to_owned(),
            )
            .await?;
        }
        Ok(())
    }

    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "upstream ZoneMinder schema updates are not reversible".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, cascades: bool) -> (String, bool) {
        (name.to_string(), cascades)
    }

    #[test]
    fn a_lone_cascading_key_is_left_alone() {
        assert_eq!(cascade_zones(&[key("Zones_ibfk_1", true)], 0), Ok(None));
        // Orphans only matter when a key has to be added.
        assert_eq!(cascade_zones(&[key("Zones_ibfk_1", true)], 3), Ok(None));
    }

    #[test]
    fn plain_keys_are_replaced_by_one_that_cascades() {
        let sql = cascade_zones(&[key("a", false), key("odd`name", false)], 0)
            .unwrap()
            .unwrap();
        assert_eq!(
            sql,
            "ALTER TABLE `Zones` DROP FOREIGN KEY `a`, DROP FOREIGN KEY `odd``name`, \
             ADD FOREIGN KEY (`MonitorId`) REFERENCES `Monitors` (`Id`) ON DELETE CASCADE"
        );
    }

    #[test]
    fn a_plain_key_beside_a_cascading_one_is_only_dropped() {
        assert_eq!(
            cascade_zones(&[key("old", false), key("new", true)], 5),
            Ok(Some("ALTER TABLE `Zones` DROP FOREIGN KEY `old`".into()))
        );
    }

    #[test]
    fn max_fps_is_only_ever_widened() {
        for narrow in ["decimal(5,2)", "decimal(5,3)", "decimal(6,2) unsigned"] {
            assert!(!holds_6_3(narrow), "{narrow}");
        }
        for wide in ["decimal(6,3)", "decimal(8,4)", "double"] {
            assert!(holds_6_3(wide), "{wide}");
        }
    }

    #[test]
    fn orphaned_zones_stop_the_change_and_say_how_many() {
        let why = cascade_zones(&[key("old", false)], 2).unwrap_err();
        assert!(why.contains("2 zones"), "{why}");
    }
}
