//! A key-layer candidate names the record that settled its value under the backing key last, so a host can read what
//! else that record settled with it without searching its own store.

use std::collections::BTreeMap;

use gil::decider::{Decider, Evidence};
use gil::key_memory::KeyMemory;
use gil::schema::{Attribute, AttributeRole, Record, Schema, SettlementKind};

const MINUTE: i64 = 60 * 10_000_000;

fn schema() -> Schema {
    let mut team = Attribute::new("team", AttributeRole::Decided);
    team.key_threshold = Some(0.5);
    Schema::new(
        "ticket",
        vec![Attribute::new("component", AttributeRole::Observed), team],
    )
    .expect("a valid schema")
}

fn record(id: &str, minute: i64, team: &str, kind: SettlementKind) -> Record {
    Record {
        id: id.to_owned(),
        values: [
            ("component".to_owned(), "vpn".to_owned()),
            ("team".to_owned(), team.to_owned()),
        ]
        .into_iter()
        .collect(),
        settled_at: minute * MINUTE,
        settlements: [("team".to_owned(), kind)].into_iter().collect(),
        ..Record::default()
    }
}

/// The record behind the first candidate's key evidence, asked about as `asking`.
fn latest(records: &[Record], asking: &str) -> Option<String> {
    let schema = schema();
    let mut decider = Decider::new(KeyMemory::default(), None);
    decider.rebuild(&schema, records);
    let known: BTreeMap<String, String> = [("component".to_owned(), "vpn".to_owned())]
        .into_iter()
        .collect();
    let answer = decider.answer_one(&schema, asking, "team", &known, &BTreeMap::new(), None);
    let first = &answer.candidates[0];
    assert_eq!(first.value, "network");
    match &first.evidence {
        Some(Evidence::Key { key, record }) => {
            assert_eq!(key.to_string(), "component: vpn");
            record.clone()
        }
        other => panic!("key evidence expected, got {other:?}"),
    }
}

#[test]
fn the_latest_settlement_of_the_value_under_the_key_by_time_not_by_arrival() {
    use SettlementKind::Enter;
    let records = [
        record("r1", 1, "network", Enter),
        record("r2", 5, "network", Enter),
        // Arrives after r2 but was settled before it.
        record("r4", 3, "network", Enter),
        // Later, but of another value.
        record("r3", 9, "desk", Enter),
    ];
    assert_eq!(latest(&records, "new"), Some("r2".to_owned()));
    // The record asked about again is no evidence for itself.
    assert_eq!(latest(&records, "r2"), Some("r4".to_owned()));
}

#[test]
fn a_value_the_application_filled_is_not_named() {
    let records = [
        record("r1", 1, "network", SettlementKind::Enter),
        record("r2", 2, "network", SettlementKind::Enter),
        record("r5", 7, "network", SettlementKind::Fill),
    ];
    assert_eq!(latest(&records, "new"), Some("r2".to_owned()));
}

#[cfg(feature = "serde")]
#[test]
fn key_evidence_reads_and_writes_the_record_beside_the_key() {
    let evidence = Evidence::Key {
        key: gil::key_memory::Key {
            attribute: "component".into(),
            value: "vpn".into(),
        },
        record: Some("r2".into()),
    };
    let json = serde_json::to_value(&evidence).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"key": {"attribute": "component", "value": "vpn", "record": "r2"}})
    );
    let without: Evidence = serde_json::from_value(
        serde_json::json!({"key": {"attribute": "component", "value": "vpn"}}),
    )
    .unwrap();
    assert!(matches!(without, Evidence::Key { record: None, .. }));
}
