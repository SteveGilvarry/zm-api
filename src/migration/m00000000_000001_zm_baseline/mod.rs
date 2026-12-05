//! Baseline migration: the full ZoneMinder schema (54 tables, 13 MySQL
//! triggers) plus seed rows, expressed as portable SeaORM DDL. Replaces
//! zm_create.sql.in (and its sourced db/*.sql fragments) as the source of
//! truth for fresh installs (issue #11, migration system phase 1).
//!
//! Legacy installs never run this migration - the upgrade bridge walks the
//! frozen zm_update-*.sql chain to the cutover release and then records this
//! migration as applied without executing it ("baseline stamping").
//!
//! DDL builders live in `tables.rs` (generated - see
//! scripts/gen_baseline_migration.py) so statements can be rendered and
//! asserted offline, following the event_synopsis pattern.

mod seeds;
mod tables;
pub(crate) mod triggers;

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DatabaseBackend, Statement};
use sea_orm_migration::sea_query::extension::postgres::Type;

pub struct Migration;

// Explicit: DeriveMigrationName resolves to the file stem, which for a
// directory module is "mod". The bridge stamps this exact string.
impl MigrationName for Migration {
    fn name(&self) -> &str {
        "m00000000_000001_zm_baseline"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let backend = manager.get_database_backend();

        if backend == DatabaseBackend::Postgres {
            for (name, variants) in tables::enum_types() {
                manager
                    .create_type(
                        Type::create()
                            .as_enum(Alias::new(name))
                            .values(variants.into_iter().map(Alias::new))
                            .to_owned(),
                    )
                    .await?;
            }
        }

        // MySQL refuses a literal default on a TEXT or BLOB column (error
        // 1101); MariaDB keeps it. ZoneMinder's zm_create.sql loads with
        // strict mode off, where MySQL drops the default with a warning, so
        // its `Monitors.Device tinytext NOT NULL default ''` has none there.
        // Create the same table: leave the default out on MySQL.
        let no_text_defaults = backend == DatabaseBackend::MySql
            && !crate::migration::mysql_compat::is_mariadb(manager).await?;
        for (_name, table_fn) in tables::all_tables() {
            let table = table_fn(backend);
            if no_text_defaults {
                let sql = crate::migration::mysql_compat::without_text_defaults(
                    &table.to_string(MysqlQueryBuilder),
                );
                manager.get_connection().execute_unprepared(&sql).await?;
            } else {
                manager.create_table(table).await?;
            }
        }

        for group in tables::all_indexes(backend) {
            for idx in group {
                manager.create_index(idx).await?;
            }
        }

        let conn = manager.get_connection();
        for stmt in seeds::seed_statements() {
            let built = backend.build(&stmt);
            let head: String = built.sql.chars().take(120).collect();
            conn.execute_raw(built).await.map_err(|e| {
                DbErr::Custom(format!(
                    "{e}
  while seeding: {head}"
                ))
            })?;
        }
        for sql in seeds::raw_seed_sql() {
            conn.execute_unprepared(sql).await?;
        }

        match backend {
            DatabaseBackend::MySql => {
                // Summary/rollup maintenance triggers (MySQL dialect).
                for (_name, sql) in triggers::mysql_triggers() {
                    conn.execute_unprepared(sql).await?;
                }
            }
            DatabaseBackend::Postgres => {
                // Seeds insert explicit auto-increment ids; advance the
                // sequences so later inserts don't collide.
                for (table, col) in triggers::autoinc_tables() {
                    let sql = format!(
                        "SELECT setval(pg_get_serial_sequence('\"{table}\"', '{col}'), \
                         (SELECT COALESCE(MAX(\"{col}\"), 0) + 1 FROM \"{table}\"), false)"
                    );
                    conn.execute_raw(Statement::from_string(backend, sql))
                        .await?;
                }
            }
            // DatabaseBackend is non-exhaustive since sea-orm 2.
            _ => {}
        }

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (name, _table_fn) in tables::all_tables().into_iter().rev() {
            manager
                .drop_table(Table::drop().table(Alias::new(name)).if_exists().to_owned())
                .await?;
        }
        if manager.get_database_backend() == DatabaseBackend::Postgres {
            for (name, _variants) in tables::enum_types() {
                manager
                    .drop_type(Type::drop().name(Alias::new(name)).if_exists().to_owned())
                    .await?;
            }
        }
        Ok(())
    }
}
