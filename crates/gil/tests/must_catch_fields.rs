//! Choosing key attributes for an attribute with values it must not miss: narrower keys never miss more of them than every
//! attribute together, and the choice says how many records they no longer hold back.

use std::collections::BTreeMap;

use gil::replay::{Choice, select_key_fields};
use gil::schema::{Attribute, AttributeRole, Record, Schema};

fn schema(observed: &[&str], decided: &str, must_catch: Option<&str>) -> Schema {
    let mut attributes: Vec<Attribute> = observed
        .iter()
        .map(|name| Attribute::new(name, AttributeRole::Observed))
        .collect();
    let mut own = Attribute::new(decided, AttributeRole::Decided);
    own.must_catch = must_catch.map(|v| vec![v.to_owned()]);
    attributes.push(own);
    Schema::new("form", attributes).unwrap()
}

fn record(i: usize, values: &[(&str, String)]) -> Record {
    Record {
        id: format!("r{i:04}"),
        values: values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
        settled_at: i as i64,
        ..Default::default()
    }
}

const CHOICE: Choice = Choice {
    target_precision: 0.8,
    minimum_answered: 10,
    counting: None,
    uncounted_batches: &[],
};

/// Customers C0–C4 in turn, a site for each; C4's owner is lee and the others' kim, but once, at the dock, C0's was lee.
fn owners() -> Vec<Record> {
    (0..200)
        .map(|i| {
            let (customer, once) = (i % 5, i == 100);
            let site = if once {
                "dock".to_owned()
            } else {
                format!("s{customer}")
            };
            let owner = if customer == 4 || once { "lee" } else { "kim" };
            record(
                i,
                &[
                    ("customer", format!("C{customer}")),
                    ("site", site),
                    ("owner", owner.to_owned()),
                ],
            )
        })
        .collect()
}

#[test]
fn a_narrower_key_that_misses_nothing_more_stands_and_says_what_it_released() {
    let chosen = select_key_fields(
        &schema(&["customer", "site"], "owner", Some("lee")),
        "owner",
        &owners(),
        CHOICE,
        0,
    );
    assert_eq!(chosen.key_fields, Some(vec!["site".to_owned()]));
    let catching = chosen.catching.unwrap();
    assert!(catching.missed <= catching.missed_by_all_fields);
    // C0 after the hundredth record: held back under the customer, answered under the site.
    assert_eq!(catching.released, 19.0);
}

/// Parts pass but for one in a hundred from the five hundredth on, all of one material and each in another batch, at both
/// sites: a batch tells nothing of the next stop, the material does.
fn defects() -> Vec<Record> {
    (0..1000)
        .map(|i| {
            let stop = i >= 500 && i % 100 < 1;
            let material = if stop {
                "M-bad".to_owned()
            } else {
                format!("M{}", i / 8)
            };
            record(
                i,
                &[
                    ("batch", format!("B{}", i % 37)),
                    ("material", material),
                    ("site", format!("S{}", i % 3)),
                    ("verdict", if stop { "stop" } else { "pass" }.to_owned()),
                ],
            )
        })
        .collect()
}

#[test]
fn a_set_that_misses_more_is_never_the_choice() {
    let observed = ["batch", "material", "site"];
    let chosen = select_key_fields(
        &schema(&observed, "verdict", Some("stop")),
        "verdict",
        &defects(),
        CHOICE,
        0,
    );
    let gain = |c: &gil::replay::ThresholdChoice| (c.precision - 0.8) * c.answered_weight;
    let batch = &chosen.trials[0];
    assert_eq!(batch.key_fields, ["batch"]);
    let missing = batch.catching.unwrap();
    assert!(missing.missed > missing.missed_by_all_fields);
    // The batch gains the most, and is passed over for what it misses.
    let own = chosen.chosen.chosen.as_ref().unwrap();
    assert!(gain(batch.replay.chosen.as_ref().unwrap()) > gain(own));
    let catching = chosen.catching.unwrap();
    assert!(catching.missed <= catching.missed_by_all_fields);
    assert_eq!(catching.missed_by_all_fields, missing.missed_by_all_fields);

    let free = select_key_fields(
        &schema(&observed, "verdict", None),
        "verdict",
        &defects(),
        CHOICE,
        0,
    );
    assert_eq!(free.catching, None);
    assert!(free.trials.iter().all(|t| t.catching.is_none()));
}
