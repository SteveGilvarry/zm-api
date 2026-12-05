//! Mirrors `db/legacy/zm_update-1.39.57.sql`: ONVIF event tags.
//! `Monitors.ONVIF_Event_Tags` tags an ONVIF alarm with the object class the
//! camera says it detected, matched through the new
//! `AI_Object_Classes.Aliases` (comma-separated words cameras use). Then, as
//! upstream's `db/camera_classes.sql` does: the `Camera` dataset for the
//! classes COCO has no class for, and starter aliases, set only where none
//! are set yet.

use sea_orm_migration::prelude::*;

use super::helpers::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The `Camera` dataset's classes, in `ClassIndex` order.
const CAMERA_CLASSES: [(&str, &str); 5] = [
    ("vehicle", "Vehicle of any kind"),
    ("animal", "Animal of any kind"),
    ("package", "Package delivered or picked up"),
    ("face", "Face"),
    ("doorbell", "Doorbell pressed"),
];

/// Starter aliases: (dataset, class, aliases).
const ALIASES: [(&str, &str, &str); 6] = [
    (
        "COCO",
        "person",
        "People,PeopleDetect,Human,HumanShapeDetect",
    ),
    ("Camera", "vehicle", "VehicleDetect"),
    ("Camera", "animal", "Pet,DogCatDetect"),
    ("Camera", "package", "PackageDeliver,PackagePickup"),
    ("Camera", "face", "FaceDetect"),
    ("Camera", "doorbell", "Visitor"),
];

async fn dataset_id(m: &SchemaManager<'_>, name: &str) -> Result<Option<i64>, DbErr> {
    m.get_connection()
        .query_one_raw(
            backend(m).build(
                Query::select()
                    .expr_as(as_i64(m, "Id"), Alias::new("id"))
                    .from(t("AI_Datasets"))
                    .and_where(Expr::col(c("Name")).eq(name)),
            ),
        )
        .await?
        .map(|r| r.try_get::<i64>("", "id"))
        .transpose()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column_if_missing(
            m,
            "Monitors",
            "ONVIF_Event_Tags",
            tinyint1(m, "ONVIF_Event_Tags", Some(false))
                .not_null()
                .to_owned(),
        )
        .await?;
        add_column_if_missing(
            m,
            "AI_Object_Classes",
            "Aliases",
            ColumnDef::new(c("Aliases")).text().null().to_owned(),
        )
        .await?;

        resync_sequence(m, "AI_Datasets", "Id").await?;
        resync_sequence(m, "AI_Object_Classes", "Id").await?;
        insert_if_absent(
            m,
            probe_eq("AI_Datasets", "Name", "Camera"),
            Query::insert()
                .into_table(t("AI_Datasets"))
                .columns([c("Name"), c("Description"), c("Version"), c("NumClasses")])
                .values_panic([
                    "Camera".into(),
                    "Objects cameras detect themselves, where COCO has no class for them".into(),
                    "1".into(),
                    5.into(),
                ])
                .to_owned(),
        )
        .await?;
        let Some(camera) = dataset_id(m, "Camera").await? else {
            return Err(DbErr::Migration(
                "the Camera dataset was not created".into(),
            ));
        };
        for (index, (class, description)) in CAMERA_CLASSES.iter().enumerate() {
            insert_if_absent(
                m,
                Query::select()
                    .expr(Expr::value(1))
                    .from(t("AI_Object_Classes"))
                    .and_where(Expr::col(c("DatasetId")).eq(camera))
                    .and_where(Expr::col(c("ClassName")).eq(*class))
                    .to_owned(),
                Query::insert()
                    .into_table(t("AI_Object_Classes"))
                    .columns([
                        c("DatasetId"),
                        c("ClassName"),
                        c("ClassIndex"),
                        c("Description"),
                    ])
                    .values_panic([
                        camera.into(),
                        (*class).into(),
                        (index as i64).into(),
                        (*description).into(),
                    ])
                    .to_owned(),
            )
            .await?;
        }

        // Aliases already set are kept: only NULLs are filled.
        for (dataset, class, aliases) in ALIASES {
            let Some(id) = dataset_id(m, dataset).await? else {
                continue;
            };
            exec_stmt(
                m,
                Query::update()
                    .table(t("AI_Object_Classes"))
                    .value(c("Aliases"), aliases)
                    .and_where(Expr::col(c("DatasetId")).eq(id))
                    .and_where(Expr::col(c("ClassName")).eq(class))
                    .and_where(Expr::col(c("Aliases")).is_null()),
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
