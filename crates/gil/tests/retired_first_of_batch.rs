//! Data the versions that carried the experimental thresholds for the first record of a batch wrote still reads: they put
//! `first_of_batch` on every attribute of a schema and six settings on every attribute of a tuning, set to nothing unless
//! the thresholds were chosen apart. Left at nothing they read as left out; with thresholds in them they are refused,
//! since nothing here answers at them.
#![cfg(feature = "serde")]

use gil::replay::{Choice, ThresholdRule};
use gil::schema::{Attribute, AttributeRole, Schema};
use gil::tuning::Tuning;
use serde_json::{Value, json};

fn schema() -> Schema {
    Schema::new(
        "ticket",
        vec![
            Attribute::new("summary", AttributeRole::Observed),
            Attribute::new("team", AttributeRole::Decided),
        ],
    )
    .expect("a valid schema")
}

/// The schema as the versions that carried the thresholds wrote it: `first_of_batch` on every attribute.
fn written_before(schema: &Schema, first_of_batch: Value) -> Value {
    let mut value = serde_json::to_value(schema).expect("serializes");
    for attribute in value["attributes"].as_array_mut().expect("attributes") {
        attribute["first_of_batch"] = first_of_batch.clone();
    }
    value
}

#[test]
fn a_schema_that_names_no_thresholds_for_first_records_reads_as_before() {
    let schema = schema();
    let old = written_before(&schema, Value::Null);
    let read: Schema = serde_json::from_value(old).expect("reads");
    assert_eq!(
        serde_json::to_value(&read).expect("serializes"),
        serde_json::to_value(&schema).expect("serializes")
    );
    assert!(
        serde_json::to_string(&read)
            .expect("serializes")
            .find("first_of_batch")
            .is_none(),
        "nothing is written for it"
    );
}

#[test]
fn a_schema_that_holds_thresholds_for_first_records_is_refused_saying_so() {
    let old = written_before(
        &schema(),
        json!({ "key_threshold": 0.6, "memory_threshold": null, "memory_floor": null }),
    );
    let refused = serde_json::from_value::<Schema>(old)
        .expect_err("thresholds nothing answers at are refused")
        .to_string();
    assert!(
        refused.contains("first record of a batch") && refused.contains("'summary'"),
        "{refused}"
    );
}

fn tuning() -> Tuning {
    let choice = Choice {
        target_precision: 0.8,
        minimum_answered: 10,
        counting: None,
        uncounted_batches: &[],
    };
    Tuning::capture(&schema(), 120, &choice, ThresholdRule::EveryBand)
}

/// The tuning as the versions that carried the thresholds wrote it: the six settings on every attribute.
fn tuning_written_before(tuning: &Tuning) -> Value {
    let mut value = serde_json::to_value(tuning).expect("serializes");
    for attribute in value["attributes"].as_array_mut().expect("attributes") {
        for key in [
            "first_key_threshold",
            "first_memory_threshold",
            "first_memory_floor",
            "first_key_promise",
            "first_memory_promise",
        ] {
            attribute[key] = Value::Null;
        }
        attribute["first_of_batch"] = json!(false);
    }
    value
}

#[test]
fn a_tuning_that_names_no_thresholds_for_first_records_reads_as_before() {
    let tuning = tuning();
    let old = tuning_written_before(&tuning);
    let read: Tuning = serde_json::from_value(old).expect("reads");
    assert_eq!(read, tuning);
    let text = serde_json::to_string(&read).expect("serializes");
    assert!(
        !text.contains("first_"),
        "nothing is written for them: {text}"
    );
}

#[test]
fn a_tuning_that_holds_thresholds_for_first_records_is_refused_saying_so() {
    let tuning = tuning();
    for (key, set) in [
        ("first_of_batch", json!(true)),
        ("first_key_threshold", json!(0.7)),
        ("first_memory_promise", json!(0.8)),
    ] {
        let mut old = tuning_written_before(&tuning);
        old["attributes"][0][key] = set;
        let refused = serde_json::from_value::<Tuning>(old)
            .expect_err("thresholds nothing answers at are refused")
            .to_string();
        assert!(
            refused.contains("first record of a batch") && refused.contains("'team'"),
            "{key}: {refused}"
        );
    }
}
