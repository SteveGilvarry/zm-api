//! Shared shape for the `Controls` seed rows several upstream updates add:
//! `INSERT ... SELECT ... WHERE NOT EXISTS (SELECT 1 FROM Controls WHERE Name = ?)`.

use sea_orm_migration::prelude::*;

use super::helpers::*;

/// Insert a Controls row keyed by `Name` unless one exists. `cols` are the
/// non-Name columns and their integer values, in upstream's order.
pub(super) async fn add_control(
    m: &SchemaManager<'_>,
    name: &str,
    control_type: &str,
    protocol: &str,
    cols: &[(&str, i32)],
) -> Result<bool, DbErr> {
    add_control_keyed(m, "Name", name, name, control_type, protocol, cols).await
}

pub(super) async fn add_control_keyed(
    m: &SchemaManager<'_>,
    key_col: &str,
    key: &str,
    name: &str,
    control_type: &str,
    protocol: &str,
    cols: &[(&str, i32)],
) -> Result<bool, DbErr> {
    insert_control(m, key_col, key, name, Some(control_type), protocol, cols).await
}

/// Insert a Controls row keyed by `key_col` unless one exists. `control_type`
/// is `None` from 1.39.39 on, when `Controls.Type` no longer exists.
pub(super) async fn insert_control(
    m: &SchemaManager<'_>,
    key_col: &str,
    key: &str,
    name: &str,
    control_type: Option<&str>,
    protocol: &str,
    cols: &[(&str, i32)],
) -> Result<bool, DbErr> {
    let mut columns = vec![c("Name")];
    let mut values: Vec<SimpleExpr> = vec![name.into()];
    if let Some(control_type) = control_type {
        columns.push(c("Type"));
        values.push(enum_val("controls_type", control_type));
    }
    columns.push(c("Protocol"));
    values.push(protocol.into());
    for (col, v) in cols {
        columns.push(c(col));
        values.push((*v).into());
    }
    insert_if_absent(
        m,
        probe_eq("Controls", key_col, key),
        Query::insert()
            .into_table(t("Controls"))
            .columns(columns)
            .values_panic(values)
            .to_owned(),
    )
    .await
}

/// Set each of `flags` to `value` on the control `name` speaking `protocol`.
/// Both must match, so a row someone has pointed at another module is kept.
pub(super) async fn set_control_flags(
    m: &SchemaManager<'_>,
    name: &str,
    protocol: &str,
    flags: &[&str],
    value: i32,
) -> Result<(), DbErr> {
    exec_stmt(
        m,
        Query::update()
            .table(t("Controls"))
            .values(flags.iter().map(|flag| (c(flag), value.into())))
            .and_where(Expr::col(c("Name")).eq(name))
            .and_where(Expr::col(c("Protocol")).eq(protocol)),
    )
    .await?;
    Ok(())
}
