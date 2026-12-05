//! ONVIF alarm events as the listener records them (ZoneMinder 1.39.57): the
//! event row (which needs `StateId` on a strict-mode MySQL), the note zmc
//! writes, and tags from the object classes and aliases in the database,
//! created when new, reused when not, linked once, cut to 64 characters.
//!
//! The listener's network side is not driven here: its transport refuses
//! loopback targets, which a fake camera in the test would be.
//!
//! Requires the test database at 1.39.57:
//!   APP_PROFILE=test-db cargo nextest run --test it_onvif_event_tags --run-ignored all

use crate::common;

use common::fixtures::{insert_monitor, unique_name, RowGuard};
use common::harness::TestApp;
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder};
use zm_api::daemon::onvif_event_listener::insert_alarm_event;
use zm_api::entity::{ai_object_classes, events, events_tags, tags};
use zm_api::onvif::event_words::{add_tag_names, event_tags, TagNames};
use zm_api::onvif::events::{NotificationMessage, SimpleItem};
use zm_api::repo::events_tags::tag_event_by_name;

fn item(name: &str, value: &str) -> SimpleItem {
    SimpleItem {
        name: name.into(),
        value: value.into(),
    }
}

#[tokio::test]
#[ignore = "requires the test database (APP_PROFILE=test-db)"]
async fn a_tapo_people_alarm_is_noted_and_tagged_person() {
    let app = TestApp::spawn().await;
    let m = insert_monitor(&app.db, "OnvifTags").await.unwrap();
    let _m = RowGuard::monitor(m.id);
    let msg = NotificationMessage {
        topic: Some("tns1:RuleEngine/TPSmartEventDetector/TPSmartEvent".into()),
        utc_time: Some("2026-11-29T10:00:00Z".into()),
        source: vec![item("Rule", "MyTPSmartEventDetectorRule")],
        data: vec![item("IsVehicle", "false"), item("IsPeople", "true")],
        ..Default::default()
    };

    let event_id = insert_alarm_event(&app.db, m.id, "ONVIF Alarm", &msg)
        .await
        .unwrap();
    let long = format!("{}{}", unique_name("x"), "y".repeat(80));
    let cut: String = long.chars().take(64).collect();
    let cut2 = cut.clone();
    let _cleanup = RowGuard::new(format!("Event#{event_id}"), move |db| async move {
        let _ = events_tags::Entity::delete_many()
            .filter(events_tags::Column::EventId.eq(event_id))
            .exec(&db)
            .await;
        let _ = tags::Entity::delete_many()
            .filter(tags::Column::Name.eq(cut2))
            .exec(&db)
            .await;
        let _ = events::Entity::delete_by_id(event_id).exec(&db).await;
    });
    let event = events::Entity::find_by_id(event_id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        event.notes.as_deref(),
        Some("TPSmartEventDetector/TPSmartEvent IsPeople (MyTPSmartEventDetectorRule)")
    );
    assert_eq!(event.cause.as_deref(), Some("ONVIF Alarm"));

    // The words the listener matches: the seeded classes and their aliases.
    let mut names = TagNames::new();
    for c in ai_object_classes::Entity::find()
        .order_by_asc(ai_object_classes::Column::Id)
        .all(&app.db)
        .await
        .unwrap()
    {
        add_tag_names(
            &mut names,
            &c.class_name,
            c.aliases.as_deref().unwrap_or(""),
        );
    }
    let wanted = event_tags(msg.topic.as_deref().unwrap(), &msg.data, &names);
    assert_eq!(wanted, ["person"]);

    let now = jiff::Timestamp::now();
    let id = tag_event_by_name(&app.db, event_id, "person", now)
        .await
        .unwrap()
        .unwrap();
    // Again: the same tag, no second tag or link.
    assert_eq!(
        tag_event_by_name(&app.db, event_id, "person", now)
            .await
            .unwrap(),
        Some(id)
    );
    let persons = tags::Entity::find()
        .filter(tags::Column::Name.eq("person"))
        .count(&app.db)
        .await
        .unwrap();
    assert_eq!(persons, 1);

    // Long names are cut to what Tags.Name holds; blank ones do nothing.
    let long_id = tag_event_by_name(&app.db, event_id, &long, now)
        .await
        .unwrap()
        .unwrap();
    let row = tags::Entity::find_by_id(long_id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.name, cut);
    assert_eq!(
        tag_event_by_name(&app.db, event_id, "   ", now)
            .await
            .unwrap(),
        None
    );

    let links = events_tags::Entity::find()
        .filter(events_tags::Column::EventId.eq(event_id))
        .count(&app.db)
        .await
        .unwrap();
    assert_eq!(links, 2);
}
