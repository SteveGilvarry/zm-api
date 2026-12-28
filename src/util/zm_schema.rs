//! What an older ZoneMinder's schema lacks.
//!
//! zm-api's entities name the columns of the newest ZoneMinder it mirrors.
//! Between [`MIN_ZM_VERSION`] and that one ZoneMinder added the few columns
//! and the one table listed here, and zm-api never adds them itself: the
//! tables are ZoneMinder's. So startup looks for them ([`load`]), and where
//! one is absent:
//!
//! - a read returns the default ZoneMinder gave the column when it added it
//!   ([`find`]);
//! - a write leaves the column out, and is refused if it would set anything
//!   but that default ([`before_save`]).
//!
//! When a new ZoneMinder version adds a column to an entity, add it to
//! [`COLUMNS`] and give the entity its [`zm_entity!`](crate::zm_entity).

use std::marker::PhantomData;
use std::sync::{Arc, RwLock};

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ConnectionTrait, DbErr, EntityTrait, IdenStatic, Iterable,
    LinkDef, Linked, QuerySelect, Select, Statement, Value,
};

/// The oldest ZoneMinder schema zm-api serves.
pub const MIN_ZM_VERSION: &str = "1.39.41";

/// A column ZoneMinder added after [`MIN_ZM_VERSION`].
#[derive(Debug, PartialEq, Eq)]
pub struct Added {
    pub table: &'static str,
    pub column: &'static str,
    /// The ZoneMinder version that added it.
    pub since: &'static str,
    default: Default,
}

/// The default ZoneMinder gave a column, in the column's own type.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Default {
    Bool(i8),
    TinyUnsigned(u8),
    SmallUnsigned(u16),
    BigUnsigned(u64),
    Text(&'static str),
    NullText,
}

impl Default {
    fn value(self) -> Value {
        match self {
            Default::Bool(v) => v.into(),
            Default::TinyUnsigned(v) => v.into(),
            Default::SmallUnsigned(v) => v.into(),
            Default::BigUnsigned(v) => v.into(),
            Default::Text(v) => v.to_string().into(),
            Default::NullText => None::<String>.into(),
        }
    }

    /// As SQL, with the signedness the entity's field decodes. Only MySQL and
    /// MariaDB hold a schema ZoneMinder made.
    fn sql(self) -> String {
        match self {
            Default::Bool(v) => v.to_string(),
            Default::TinyUnsigned(v) => format!("CAST({v} AS UNSIGNED)"),
            Default::SmallUnsigned(v) => format!("CAST({v} AS UNSIGNED)"),
            Default::BigUnsigned(v) => format!("CAST({v} AS UNSIGNED)"),
            Default::Text(v) => format!("'{v}'"),
            Default::NullText => "CAST(NULL AS CHAR)".into(),
        }
    }
}

const fn added(
    table: &'static str,
    column: &'static str,
    since: &'static str,
    default: Default,
) -> Added {
    Added {
        table,
        column,
        since,
        default,
    }
}

/// Every column added since [`MIN_ZM_VERSION`].
pub const COLUMNS: &[Added] = &[
    added("MonitorActions", "Schedule", "1.39.42", Default::Text("")),
    added(
        "Monitors",
        "Go2RTCDisableBackChannel",
        "1.39.45",
        Default::Bool(1),
    ),
    added("Zones", "ObjectCoords", "1.39.54", Default::NullText),
    added("Filters", "AutoTag", "1.39.55", Default::TinyUnsigned(0)),
    added("Filters", "AutoTagId", "1.39.55", Default::BigUnsigned(0)),
    added("AI_Object_Classes", "Aliases", "1.39.57", Default::NullText),
    added("Monitors", "ONVIF_Event_Tags", "1.39.57", Default::Bool(0)),
    added("Monitors", "CPUAffinity", "1.39.62", Default::Bool(0)),
    added(
        "Monitors",
        "LastWidth",
        "1.39.63",
        Default::SmallUnsigned(0),
    ),
    added(
        "Monitors",
        "LastHeight",
        "1.39.63",
        Default::SmallUnsigned(0),
    ),
];

/// The table added since [`MIN_ZM_VERSION`], and the version that added it.
const CRON_JOBS: (&str, &str) = ("CronJobs", "1.39.43");

/// What the database lacks.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Missing {
    pub columns: Vec<&'static Added>,
    pub cron_jobs: bool,
}

impl Missing {
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty() && !self.cron_jobs
    }
}

/// `Zones.ObjectCoords (1.39.54), …`, for the log.
impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<String> = self
            .columns
            .iter()
            .map(|c| format!("{}.{} ({})", c.table, c.column, c.since))
            .collect();
        if self.cron_jobs {
            parts.push(format!("{} ({})", CRON_JOBS.0, CRON_JOBS.1));
        }
        f.write_str(&parts.join(", "))
    }
}

/// Process-wide, like the one database zm-api serves. Empty until [`load`].
static MISSING: RwLock<Option<Arc<Missing>>> = RwLock::new(None);

fn missing() -> Option<Arc<Missing>> {
    MISSING.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Look for the added columns and table, and remember what isn't there. A
/// table that is absent altogether lacks nothing: the database is empty and
/// the baseline creates it.
pub async fn load<C: ConnectionTrait>(conn: &C) -> Result<Arc<Missing>, DbErr> {
    let schema = match conn.get_database_backend() {
        sea_orm::DatabaseBackend::MySql => "DATABASE()",
        _ => "current_schema()",
    };
    let rows = conn
        .query_all_raw(Statement::from_string(
            conn.get_database_backend(),
            format!(
                "SELECT TABLE_NAME AS t, COLUMN_NAME AS c FROM information_schema.COLUMNS \
                 WHERE TABLE_SCHEMA = {schema}"
            ),
        ))
        .await?;
    let present = rows
        .iter()
        .map(|r| Ok((r.try_get("", "t")?, r.try_get("", "c")?)))
        .collect::<Result<Vec<(String, String)>, DbErr>>()?;
    let table = |name: &str| present.iter().any(|(t, _)| t == name);
    let found = Arc::new(Missing {
        columns: COLUMNS
            .iter()
            .filter(|a| table(a.table))
            .filter(|a| !present.iter().any(|(t, c)| t == a.table && c == a.column))
            .collect(),
        cron_jobs: table("Monitors") && !table(CRON_JOBS.0),
    });
    *MISSING.write().unwrap_or_else(|e| e.into_inner()) =
        (!found.is_empty()).then(|| found.clone());
    Ok(found)
}

/// Err when ZoneMinder is too old to have scheduled tasks.
pub fn require_cron_jobs() -> Result<(), String> {
    match missing() {
        Some(m) if m.cron_jobs => Err(format!(
            "scheduled tasks need ZoneMinder {} or newer",
            CRON_JOBS.1
        )),
        _ => Ok(()),
    }
}

/// Err when ZoneMinder is too old to take a monitor's size from its camera.
pub fn require_camera_size() -> Result<(), String> {
    match missing().and_then(|m| m.columns.iter().find(|c| c.column == "LastWidth").copied()) {
        Some(added) => Err(format!(
            "a width or height of 0, for the camera's own size, needs ZoneMinder {} or newer",
            added.since
        )),
        None => Ok(()),
    }
}

/// A link of no hops: the only public way to an untouched `Select`.
struct Itself<E>(PhantomData<E>);

impl<E: EntityTrait> Linked for Itself<E> {
    type FromEntity = E;
    type ToEntity = E;
    fn link(&self) -> Vec<LinkDef> {
        Vec::new()
    }
}

/// `EntityTrait::find`, reading ZoneMinder's default for each missing column.
pub fn find<E: EntityTrait>() -> Select<E> {
    let all = Itself(PhantomData::<E>).find_linked();
    match missing() {
        Some(m) => find_without(all, &m),
        None => all,
    }
}

fn find_without<E: EntityTrait>(all: Select<E>, missing: &Missing) -> Select<E> {
    let absent = in_table::<E>(missing);
    if absent.is_empty() {
        return all;
    }
    let present = E::Column::iter().filter(|c| !absent.iter().any(|a| a.column == c.as_str()));
    absent
        .iter()
        .fold(all.select_only().columns(present), |select, a| {
            select.expr_as(Expr::cust(a.default.sql()), a.column)
        })
}

fn in_table<E: EntityTrait>(missing: &Missing) -> Vec<&'static Added> {
    let table = E::default();
    let table = table.table_name();
    missing
        .columns
        .iter()
        .copied()
        .filter(|a| a.table == table)
        .collect()
}

/// What starts the message of a write refused because ZoneMinder is too old,
/// so the error mapping can tell it from a database fault.
const TOO_OLD: &str = "ZoneMinder is too old: ";

/// `ActiveModelBehavior::before_save`: keep missing columns out of the
/// statement, and refuse to drop a value silently.
pub fn before_save<A: ActiveModelTrait>(model: A) -> Result<A, DbErr> {
    match missing() {
        Some(m) => save_without(model, &m),
        None => Ok(model),
    }
}

fn save_without<A: ActiveModelTrait>(mut model: A, missing: &Missing) -> Result<A, DbErr> {
    for added in in_table::<A::Entity>(missing) {
        let Some(column) =
            <A::Entity as EntityTrait>::Column::iter().find(|c| c.as_str() == added.column)
        else {
            continue;
        };
        if let ActiveValue::Set(value) = model.get(column) {
            if value != added.default.value() {
                return Err(DbErr::Custom(format!(
                    "{TOO_OLD}{}.{} needs ZoneMinder {} or newer. After upgrading ZoneMinder, \
                     restart zm-api",
                    added.table, added.column, added.since
                )));
            }
        }
        model.not_set(column);
    }
    Ok(model)
}

/// The message for the caller when `err` is a write [`before_save`] refused.
pub fn too_old(err: &DbErr) -> Option<&str> {
    match err {
        DbErr::Custom(message) => message.strip_prefix(TOO_OLD),
        _ => None,
    }
}

/// The `Entity` of a table in [`COLUMNS`]. Leave `table_name` out of the
/// model's `#[sea_orm(...)]`, so that `DeriveEntityModel` doesn't make one.
#[macro_export]
macro_rules! zm_entity {
    ($table:literal) => {
        #[derive(Copy, Clone, Default, Debug)]
        pub struct Entity;

        impl sea_orm::EntityName for Entity {
            fn table_name(&self) -> &'static str {
                $table
            }
        }

        impl sea_orm::Iden for Entity {
            fn unquoted(&self) -> &str {
                $table
            }
        }

        impl sea_orm::IdenStatic for Entity {
            fn as_str(&self) -> &'static str {
                $table
            }
        }

        impl sea_orm::EntityTrait for Entity {
            type Model = Model;
            type ModelEx = Model;
            type ActiveModel = ActiveModel;
            type ActiveModelEx = ActiveModel;
            type Column = Column;
            type PrimaryKey = PrimaryKey;
            type Relation = Relation;

            fn find() -> sea_orm::Select<Self> {
                $crate::util::zm_schema::find()
            }
        }

        #[async_trait::async_trait]
        impl sea_orm::ActiveModelBehavior for ActiveModel {
            async fn before_save<C>(self, _db: &C, _insert: bool) -> Result<Self, sea_orm::DbErr>
            where
                C: sea_orm::ConnectionTrait,
            {
                $crate::util::zm_schema::before_save(self)
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{ai_object_classes, filters, monitor_actions, monitors, zones};
    use sea_orm::{DatabaseBackend, QueryTrait, Set};

    fn all_missing() -> Missing {
        Missing {
            columns: COLUMNS.iter().collect(),
            cron_jobs: true,
        }
    }

    /// A name that matches no entity column would never be left out.
    #[test]
    fn every_column_belongs_to_its_entity() {
        fn names<E: EntityTrait>() -> (String, Vec<&'static str>) {
            (
                E::default().table_name().to_string(),
                E::Column::iter().map(|c| c.as_str()).collect(),
            )
        }
        let entities = [
            names::<monitors::Entity>(),
            names::<zones::Entity>(),
            names::<filters::Entity>(),
            names::<monitor_actions::Entity>(),
            names::<ai_object_classes::Entity>(),
        ];
        for a in COLUMNS {
            let (_, columns) = entities
                .iter()
                .find(|(table, _)| table == a.table)
                .unwrap_or_else(|| panic!("{} has no zm_entity!", a.table));
            assert!(columns.contains(&a.column), "{}.{}", a.table, a.column);
        }
    }

    #[test]
    fn a_read_names_no_missing_column() {
        let sql = |m: &Missing| {
            find_without(Itself(PhantomData::<zones::Entity>).find_linked(), m)
                .build(DatabaseBackend::MySql)
                .to_string()
        };
        let old = sql(&all_missing());
        assert!(!old.contains("`Zones`.`ObjectCoords`"), "{old}");
        assert!(
            old.contains("CAST(NULL AS CHAR) AS `ObjectCoords`"),
            "{old}"
        );
        assert!(old.contains("`Zones`.`Coords`"), "{old}");
        let new = sql(&Missing::default());
        assert!(new.contains("`Zones`.`ObjectCoords`"), "{new}");
    }

    #[test]
    fn a_write_drops_a_default_and_refuses_anything_else() {
        let model = |v| filters::ActiveModel {
            auto_tag: Set(v),
            auto_archive: Set(1),
            ..std::default::Default::default()
        };
        let saved = save_without(model(0), &all_missing()).unwrap();
        assert!(saved.auto_tag.is_not_set());
        assert_eq!(saved.auto_archive, Set(1));

        let err = save_without(model(1), &all_missing()).unwrap_err();
        let message = too_old(&err).expect("told apart from a database fault");
        assert!(
            message.contains("Filters.AutoTag") && message.contains("1.39.55"),
            "{message}"
        );

        let kept = save_without(model(1), &Missing::default()).unwrap();
        assert_eq!(kept.auto_tag, Set(1));
    }
}
