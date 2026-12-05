//! What an ONVIF alarm says it detected, for the event note and the event's
//! tags: a port of ZoneMinder 1.39.57's `ONVIFEventNote`, `ONVIFAddTagNames`
//! and `ONVIFEventTags` (`src/zm_monitor_onvif.cpp`), so an event zm-api's
//! listener opens reads and is tagged as one zmc opened would be. The tests are
//! ZoneMinder's own (`tests/zm_onvif_event_note.cpp`).
//!
//! The rules hold across vendors rather than per camera:
//!
//! ```text
//!   Reolink  MyRuleDetector/PeopleDetect                                  -> person
//!   Tapo     TPSmartEventDetector/TPSmartEvent IsPeople (MyTPSmart...Rule) -> person
//!   Ajax     ObjectDetection/Object ClassTypes=Human Vehicle (AjaxObjectRule) -> person, vehicle
//! ```
//!
//! Notes: namespace prefixes stripped from every topic segment, a leading
//! `RuleEngine/` dropped, inactive / empty / per-object-id items left out,
//! items that only say "active" reduced to their name, the Source `Rule` in
//! parentheses. Tags: words from the items and the topic's last segment,
//! matched case-insensitively against object class names and their aliases;
//! the last topic segment itself when nothing matches.

use std::collections::HashMap;

use super::events::SimpleItem;

/// Lower-case word -> the object class (`AI_Object_Classes.ClassName`) it
/// names.
pub type TagNames = HashMap<String, String>;

/// Values that say an alarm or item is inactive. `0`, `00`, ... also do.
const INACTIVE_VALUES: [&str; 7] = ["false", "inactive", "off", "no", "idle", "normal", "closed"];
/// Item values that say the item is active, so its name says it all.
const ACTIVE_VALUES: [&str; 4] = ["true", "active", "on", "yes"];
/// Item names that only say the topic is active (ONVIF Core); dropped when
/// they do. `1` counts as active for these.
const STATE_NAMES: [&str; 2] = ["state", "logicalstate"];
/// Item names whose value changes per object rather than per detection.
const ID_NAMES: [&str; 1] = ["objectid"];
/// Topic roots left off the front of the note: the root of every analytics topic.
const NOTE_DROPPED_ROOTS: [&str; 1] = ["ruleengine"];

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}

/// The part after the last `:` (`tns1:RuleEngine` -> `RuleEngine`).
fn local_name(s: &str) -> &str {
    s.rsplit_once(':').map_or(s, |(_, local)| local)
}

fn value_is_inactive(value: &str) -> bool {
    INACTIVE_VALUES.contains(&value.to_lowercase().as_str())
        || (!value.is_empty() && value.bytes().all(|b| b == b'0'))
}

/// A flag such as `IsPeople`, in any case: "Is" then a capital.
fn is_flag_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() > 2 && name[..2].eq_ignore_ascii_case("is") && b[2].is_ascii_uppercase()
}

/// The topic's segments, without namespace prefixes, whitespace or empties.
fn topic_segments(topic: &str) -> Vec<&str> {
    topic
        .split('/')
        .map(|raw| local_name(trim(raw)))
        .filter(|s| !s.is_empty())
        .collect()
}

/// `Some((value, active))` when `item` says more than that the topic is
/// active: its trimmed value, and whether that is an active word (or `1` for
/// a flag or state item), in which case the item's name carries the meaning.
fn telling(item: &SimpleItem) -> Option<(&str, bool)> {
    let value = trim(&item.value);
    let name = item.name.to_lowercase();
    if value.is_empty() || value_is_inactive(value) || ID_NAMES.contains(&name.as_str()) {
        return None;
    }
    let lower = value.to_lowercase();
    let is_state = STATE_NAMES.contains(&name.as_str());
    let active = ACTIVE_VALUES.contains(&lower.as_str())
        || (lower == "1" && (is_state || is_flag_name(&item.name)));
    (!(is_state && active)).then_some((value, active))
}

/// The event note for an alarm (`ONVIFEventNote`).
pub fn event_note(topic: &str, items: &[SimpleItem], rule: &str) -> String {
    let mut segments = topic_segments(topic);
    if segments.len() > 1 && NOTE_DROPPED_ROOTS.contains(&segments[0].to_lowercase().as_str()) {
        segments.remove(0);
    }
    let mut note = segments.join("/");
    if note.is_empty() {
        note = trim(topic).to_string(); // nothing left to tidy
    }
    for item in items {
        let Some((value, active)) = telling(item) else {
            continue;
        };
        if item.name.is_empty() {
            if !active {
                note.push(' ');
                note.push_str(value);
            }
        } else if active {
            note.push(' ');
            note.push_str(&item.name);
        } else {
            note.push_str(&format!(" {}={value}", item.name));
        }
    }
    if !rule.is_empty() {
        note.push_str(&format!(" ({rule})"));
    }
    note
}

/// Add an object class and its comma-separated aliases (`ONVIFAddTagNames`).
/// A class name never displaces an existing word; an alias always does, so an
/// alias wins over a class name whichever is added first.
pub fn add_tag_names(names: &mut TagNames, class_name: &str, aliases: &str) {
    if class_name.is_empty() {
        return;
    }
    names
        .entry(class_name.to_lowercase())
        .or_insert_with(|| class_name.to_string());
    for alias in aliases.split(',') {
        let lower = trim(alias).to_lowercase();
        if !lower.is_empty() {
            names.insert(lower, class_name.to_string());
        }
    }
}

/// The tags for an alarm (`ONVIFEventTags`): every object class it names, in
/// order and once each, else the topic's last segment, else none.
pub fn event_tags(topic: &str, items: &[SimpleItem], names: &TagNames) -> Vec<String> {
    let segments = topic_segments(topic);
    let mut words: Vec<&str> = Vec::new();
    for item in items {
        let Some((value, active)) = telling(item) else {
            continue;
        };
        if active {
            words.push(if is_flag_name(&item.name) {
                &item.name[2..]
            } else {
                &item.name
            });
        } else {
            words.extend(value.split([' ', ',']).filter(|w| !w.is_empty()));
        }
    }
    if let Some(last) = segments.last() {
        words.push(last);
    }
    let mut tags: Vec<String> = Vec::new();
    for word in words {
        if let Some(class) = names.get(&word.to_lowercase()) {
            if !tags.contains(class) {
                tags.push(class.clone());
            }
        }
    }
    if tags.is_empty() {
        if let Some(last) = segments.last() {
            tags.push((*last).to_string()); // no object named
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    type Pairs<'a> = &'a [(&'a str, &'a str)];
    /// (topic, items, rule, note)
    type NoteCase<'a> = (&'a str, Pairs<'a>, &'a str, &'a str);
    /// (topic, items, tags)
    type TagCase<'a> = (&'a str, Pairs<'a>, &'a [&'a str]);

    fn items(pairs: &[(&str, &str)]) -> Vec<SimpleItem> {
        pairs
            .iter()
            .map(|(n, v)| SimpleItem {
                name: (*n).into(),
                value: (*v).into(),
            })
            .collect()
    }

    #[test]
    fn notes() {
        let cases: &[NoteCase] = &[
            (
                "tns1:RuleEngine/MyRuleDetector/PeopleDetect",
                &[("State", "true")],
                "",
                "MyRuleDetector/PeopleDetect",
            ),
            (
                "tns1:RuleEngine/TPSmartEventDetector/TPSmartEvent",
                &[("IsPeople", "true")],
                "MyTPSmartEventDetectorRule",
                "TPSmartEventDetector/TPSmartEvent IsPeople (MyTPSmartEventDetectorRule)",
            ),
            (
                "tns1:RuleEngine/ObjectDetection/Object",
                &[("ClassTypes", "Human Vehicle")],
                "AjaxObjectRule",
                "ObjectDetection/Object ClassTypes=Human Vehicle (AjaxObjectRule)",
            ),
            (
                "tns1:RuleEngine/tnsajax:MotionDetector/Detection",
                &[("Detected", "true")],
                "",
                "MotionDetector/Detection Detected",
            ),
            (
                "tns1:Device/Trigger/tnshik:AlarmIn",
                &[("State", "true")],
                "",
                "Device/Trigger/AlarmIn",
            ),
            (
                "tns1:VideoSource/MotionAlarm",
                &[("State", "true")],
                "",
                "VideoSource/MotionAlarm",
            ),
            ("tns1:RuleEngine", &[("State", "true")], "", "RuleEngine"),
            (
                "tns1:RuleEngine/MotionRegionDetector/Motion",
                &[("State", "1")],
                "",
                "MotionRegionDetector/Motion",
            ),
            (
                "tns1:Device/Trigger/Relay",
                &[("LogicalState", "active")],
                "",
                "Device/Trigger/Relay",
            ),
            (
                "tns1:Device/Trigger/DigitalInput",
                &[("State", "Open")],
                "",
                "Device/Trigger/DigitalInput State=Open",
            ),
            (
                "tns1:RuleEngine/TPSmartEventDetector/TPSmartEvent",
                &[
                    ("IsVehicle", "false"),
                    ("IsMotion", "Idle"),
                    ("Count", "00"),
                    ("IsPeople", "true"),
                ],
                "",
                "TPSmartEventDetector/TPSmartEvent IsPeople",
            ),
            (
                "tns1:RuleEngine/LineDetector/Crossed",
                &[("ObjectId", "17")],
                "MyLineDetectorRule",
                "LineDetector/Crossed (MyLineDetectorRule)",
            ),
            (
                "tns1:RuleEngine/Foo/Bar",
                &[("Zone", ""), ("Direction", " Left \n")],
                "",
                "Foo/Bar Direction=Left",
            ),
            ("tns1:RuleEngine/Foo/Bar", &[("", "true")], "", "Foo/Bar"),
            (
                "tns1:RuleEngine/Foo/Bar",
                &[("", "LeftToRight")],
                "",
                "Foo/Bar LeftToRight",
            ),
            (
                "VideoSource/MotionAlarm",
                &[],
                "",
                "VideoSource/MotionAlarm",
            ),
            (" tns1: ", &[("State", "true")], "", "tns1:"),
            ("///", &[], "", "///"),
            (
                "\n  tns1:RuleEngine/MyRuleDetector/Package \n",
                &[("State", "true")],
                "",
                "MyRuleDetector/Package",
            ),
        ];
        for (topic, pairs, rule, want) in cases {
            assert_eq!(
                event_note(topic, &items(pairs), rule),
                *want,
                "{topic:?} {pairs:?}"
            );
        }
    }

    #[test]
    fn tag_names() {
        let mut names = TagNames::new();
        add_tag_names(&mut names, "person", " People ,,PeopleDetect, ");
        let want: TagNames = [
            ("person", "person"),
            ("people", "person"),
            ("peopledetect", "person"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        assert_eq!(names, want);

        let mut names = TagNames::new();
        add_tag_names(&mut names, "car", "");
        add_tag_names(&mut names, "vehicle", "Car");
        add_tag_names(&mut names, "truck", "");
        add_tag_names(&mut names, "lorry", "truck");
        add_tag_names(&mut names, "TRUCK", "");
        assert_eq!(names["car"], "vehicle");
        assert_eq!(names["truck"], "lorry");

        let mut names = TagNames::new();
        add_tag_names(&mut names, "", "Human");
        assert!(names.is_empty());
    }

    fn seed() -> TagNames {
        let mut names = TagNames::new();
        for (class, aliases) in [
            ("person", "People,PeopleDetect,Human,HumanShapeDetect"),
            ("car", ""),
            ("vehicle", "VehicleDetect"),
            ("animal", "Pet,DogCatDetect"),
            ("package", "PackageDeliver,PackagePickup"),
            ("face", "FaceDetect"),
            ("doorbell", "Visitor"),
        ] {
            add_tag_names(&mut names, class, aliases);
        }
        names
    }

    #[test]
    fn tags() {
        let names = seed();
        let smart = "tns1:RuleEngine/TPSmartEventDetector/TPSmartEvent";
        let object = "tns1:RuleEngine/ObjectDetection/Object";
        let cases: &[TagCase] = &[
            (
                "tns1:RuleEngine/MyRuleDetector/PeopleDetect",
                &[("State", "true")],
                &["person"],
            ),
            (
                "tns1:RuleEngine/MyRuleDetector/VehicleDetect",
                &[("State", "true")],
                &["vehicle"],
            ),
            (
                "tns1:RuleEngine/MyRuleDetector/DogCatDetect",
                &[("State", "true")],
                &["animal"],
            ),
            (
                "tns1:RuleEngine/MyRuleDetector/FaceDetect",
                &[("State", "true")],
                &["face"],
            ),
            (
                "tns1:RuleEngine/MyRuleDetector/Package",
                &[("State", "true")],
                &["package"],
            ),
            (
                "tns1:RuleEngine/MyRuleDetector/Visitor",
                &[("State", "true")],
                &["doorbell"],
            ),
            (
                "tns1:UserAlarm/IVA/HumanShapeDetect",
                &[("State", "true")],
                &["person"],
            ),
            (smart, &[("IsPeople", "true")], &["person"]),
            (
                smart,
                &[("IsVehicle", "false"), ("IsPet", "true")],
                &["animal"],
            ),
            (smart, &[("IsPackageDeliver", "true")], &["package"]),
            (smart, &[("isPeople", "true")], &["person"]),
            (smart, &[("IsPeople", "1")], &["person"]),
            (
                object,
                &[("ClassTypes", "Human Vehicle")],
                &["person", "vehicle"],
            ),
            (object, &[("ClassTypes", "ANIMAL")], &["animal"]),
            (
                object,
                &[("ClassTypes", "Human, Vehicle")],
                &["person", "vehicle"],
            ),
            (
                object,
                &[("ClassTypes", ",Human,,Vehicle,")],
                &["person", "vehicle"],
            ),
            (
                "tns1:RuleEngine/MyRuleDetector/PeopleDetect",
                &[("ClassTypes", "Human")],
                &["person"],
            ),
            (object, &[("ClassTypes", "Car")], &["car"]),
            (
                "tns1:VideoSource/MotionAlarm",
                &[("State", "true")],
                &["MotionAlarm"],
            ),
            (
                "tns1:RuleEngine/CellMotionDetector/Motion",
                &[("IsMotion", "true")],
                &["Motion"],
            ),
            (smart, &[("IsLineCross", "true")], &["TPSmartEvent"]),
            (
                "tns1:RuleEngine/LineDetector/Crossed",
                &[("ObjectId", "4")],
                &["Crossed"],
            ),
            ("tns1:RuleEngine/Foo/Bar", &[("Island", "true")], &["Bar"]),
            ("", &[], &[]),
            ("///", &[("State", "true")], &[]),
        ];
        for (topic, pairs, want) in cases {
            assert_eq!(
                event_tags(topic, &items(pairs), &names),
                *want,
                "{topic:?} {pairs:?}"
            );
        }
        // No object classes: the last topic segment.
        assert_eq!(
            event_tags(
                "tns1:RuleEngine/MyRuleDetector/PeopleDetect",
                &items(&[("State", "true")]),
                &TagNames::new()
            ),
            ["PeopleDetect"]
        );
    }
}
