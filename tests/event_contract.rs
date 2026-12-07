//! Guards the webhook contract documented in `plugins.example/webhook/`.
//!
//! Webhooks are not implemented yet, but the sample payloads are what external
//! scripts will be written against. If someone changes `Event`, this fails
//! rather than letting the documentation quietly become wrong.

use serde_json::Value;
use spoolodex::events::Event;

fn sample(name: &str) -> Value {
    let raw = match name {
        "spool-created" => {
            include_str!("../plugins.example/webhook/sample-spool-created.json")
        }
        "spool-moved" => include_str!("../plugins.example/webhook/sample-spool-moved.json"),
        "location-created" => {
            include_str!("../plugins.example/webhook/sample-location-created.json")
        }
        other => panic!("no sample named {other}"),
    };

    serde_json::from_str(raw).expect("sample payload should be valid JSON")
}

#[test]
fn spool_created_matches_the_documented_sample() {
    let actual = serde_json::to_value(Event::SpoolCreated {
        spool_id: 1,
        short_code: "SP-0001".to_string(),
    })
    .expect("serialise event");

    assert_eq!(actual, sample("spool-created"));
}

#[test]
fn spool_moved_matches_the_documented_sample() {
    let actual = serde_json::to_value(Event::SpoolMoved {
        spool_id: 1,
        to_location_id: Some(2),
    })
    .expect("serialise event");

    assert_eq!(actual, sample("spool-moved"));
}

#[test]
fn location_created_matches_the_documented_sample() {
    let actual = serde_json::to_value(Event::LocationCreated {
        location_id: 1,
        short_code: "BIN-0001".to_string(),
    })
    .expect("serialise event");

    assert_eq!(actual, sample("location-created"));
}

#[test]
fn spool_moved_allows_a_null_target() {
    // Unassigning a spool has no destination; the contract says null, not an
    // omitted field.
    let actual = serde_json::to_value(Event::SpoolMoved {
        spool_id: 1,
        to_location_id: None,
    })
    .expect("serialise event");

    assert_eq!(actual["to_location_id"], Value::Null);
}

#[test]
fn every_event_carries_a_type_tag() {
    let events = [
        Event::SpoolCreated {
            spool_id: 1,
            short_code: "SP-0001".to_string(),
        },
        Event::SpoolMoved {
            spool_id: 1,
            to_location_id: Some(2),
        },
        Event::LocationCreated {
            location_id: 1,
            short_code: "BIN-0001".to_string(),
        },
    ];

    for event in events {
        let value = serde_json::to_value(event).expect("serialise event");
        assert!(
            value["type"].as_str().is_some(),
            "every event needs a string 'type' tag: {value}"
        );
    }
}
