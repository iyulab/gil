//! Decisions the host picked by a rule — because they looked doubtful — and had settled by someone who did not see the
//! answer. Not drawn, they are not checks: memory learns them, but neither choosing thresholds nor the realized precision
//! counts them, whatever `counting` says. Usage reports them apart.

use gil::decider::Source;
use gil::key_memory::KeyMemory;
use gil::lexical_memory::LexicalMemory;
use gil::replay::{Choice, LayerOptions, LayerThresholds, select_layers};
use gil::schema::{Attribute, AttributeRole, Record, Schema, Settlement, SettlementKind};
use gil::usage::usage;

const MINUTE: i64 = 60 * 10_000_000;
const TEAMS: [&str; 2] = ["network", "desk"];

fn schema() -> Schema {
    Schema::new(
        "ticket",
        vec![
            Attribute::new("source", AttributeRole::Observed),
            Attribute::new("team", AttributeRole::Decided),
        ],
    )
    .expect("a valid schema")
}

/// Two sources, 600 records each, in turn; each source's team is its own, except every fifth record of a source, which
/// was picked as doubtful and settled as the other team, by `picked_as`.
fn stream(picked_as: SettlementKind) -> Vec<Record> {
    (0..1200)
        .map(|n| {
            let source = n % 2;
            let picked = (n / 2) % 5 == 4;
            let team = TEAMS[(source + usize::from(picked)) % 2];
            let kind = if picked {
                picked_as
            } else {
                SettlementKind::Enter
            };
            Record {
                id: format!("t{n}"),
                values: [
                    ("source".to_owned(), format!("s{source}")),
                    ("team".to_owned(), team.to_owned()),
                ]
                .into_iter()
                .collect(),
                settled_at: n as i64 * MINUTE,
                settlements: [("team".to_owned(), kind)].into_iter().collect(),
                ..Record::default()
            }
        })
        .collect()
}

fn chosen(records: &[Record], counting: Option<&[SettlementKind]>) -> LayerThresholds {
    select_layers(
        &mut KeyMemory::default(),
        &mut LexicalMemory::default(),
        &schema(),
        "team",
        records,
        Choice {
            target_precision: 0.95,
            minimum_answered: 30,
            counting,
            uncounted_batches: &[],
        },
        LayerOptions::default(),
    )
}

const COUNTING: [SettlementKind; 2] = [SettlementKind::Enter, SettlementKind::Check];

/// Counted as entered, the picked decisions pull the key layer under its target: it does not answer. Picked, they are left
/// out, and the key layer answers what the other decisions bear out.
#[test]
fn picked_decisions_do_not_pull_the_promise_toward_why_they_were_picked() {
    let entered = chosen(&stream(SettlementKind::Enter), Some(&COUNTING));
    assert!(entered.key.chosen.is_none(), "{:?}", entered.key.chosen);

    let picked = chosen(&stream(SettlementKind::Picked), Some(&COUNTING));
    let key = picked.key.chosen.as_ref().expect("the key layer answers");
    assert!(key.precision >= 0.95, "{}", key.precision);
    assert!(picked.key.lookups < entered.key.lookups);
}

/// Left out whatever `counting` says — counting every kind, or naming `Picked` itself, counts none of them.
#[test]
fn picked_decisions_are_never_counted() {
    let records = stream(SettlementKind::Picked);
    let listed = chosen(&records, Some(&COUNTING));
    let every_kind = chosen(&records, None);
    let naming_it = chosen(
        &records,
        Some(&[SettlementKind::Enter, SettlementKind::Picked]),
    );
    assert_eq!(listed, every_kind);
    assert_eq!(listed, naming_it);
}

/// Usage counts a picked decision as a decision not answered, judges it against the answer the record keeps, apart, and
/// leaves it out of the precision.
#[test]
fn usage_reports_picked_decisions_apart() {
    let decided = Schema::new(
        "ticket",
        vec![Attribute::new("team", AttributeRole::Decided)],
    )
    .unwrap();
    let record = |id: &str, answer: Option<&str>, settled: &str, kind: SettlementKind| {
        let mut record = Record {
            id: id.to_owned(),
            values: [("team".to_owned(), settled.to_owned())]
                .into_iter()
                .collect(),
            settlements: [("team".to_owned(), kind)].into_iter().collect(),
            ..Record::default()
        };
        if let Some(answer) = answer {
            record
                .suggested
                .insert("team".to_owned(), answer.to_owned());
            record.sources.insert("team".to_owned(), Source::KeyMemory);
        }
        record
    };
    let records = [
        record("a", Some("network"), "network", SettlementKind::Accept),
        record("b", Some("network"), "desk", SettlementKind::Picked),
        record("c", Some("network"), "network", SettlementKind::Picked),
        record("d", None, "desk", SettlementKind::Picked),
    ];
    let team = &usage(&decided, &records)["team"];
    assert_eq!((team.decisions, team.answered), (4, 1));
    assert_eq!(
        (team.picked, team.picked_judged, team.picked_right),
        (3, 2, 1)
    );
    assert_eq!(team.realized(), Some(1.0));
    assert_eq!(team.entered, 0);
}

#[test]
fn a_picked_settlement_is_spelled_and_built_like_the_others() {
    assert_eq!(
        SettlementKind::parse("Picked"),
        Some(SettlementKind::Picked)
    );
    let built = Settlement::new(SettlementKind::Picked, Some("desk"), None, None).unwrap();
    assert_eq!(built, Settlement::picked("desk"));
    assert!(Settlement::new(SettlementKind::Picked, None, None, None).is_err());
}
