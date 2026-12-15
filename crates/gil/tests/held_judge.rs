//! Records held back by a value to catch: asking a judge there, and the threshold it is trusted at.

use gil::decider::{Decider, ExternalCandidate, Source};
use gil::key_memory::{KeyMemory, Lookup};
use gil::replay::{
    Choice, JudgedDecision, held_decisions, select_held_threshold, select_score_threshold,
};
use gil::schema::{Attribute, AttributeRole, Record, Schema, SettlementKind};
use std::collections::BTreeMap;

fn schema(ask: bool) -> Schema {
    let mut level = Attribute::new("level", AttributeRole::Decided);
    level.must_catch = Some(vec!["high".into()]);
    level.ask_when_caught = ask;
    Schema::new(
        "log",
        vec![
            Attribute::new("template", AttributeRole::Observed),
            Attribute::new("host", AttributeRole::Observed),
            level,
        ],
    )
    .unwrap()
}

fn line(id: usize, template: &str, level: &str) -> Record {
    Record {
        id: format!("r{id:04}"),
        settled_at: id as i64,
        values: [("template", template), ("level", level)]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into(),
        ..Record::default()
    }
}

fn decider(schema: &Schema) -> Decider {
    let mut decider = Decider::new(KeyMemory::default(), None);
    let mut records: Vec<Record> = (0..299).map(|i| line(i, "mixed", "low")).collect();
    records.push(line(299, "mixed", "high"));
    decider.rebuild(schema, &records);
    decider
}

fn known(template: &str) -> BTreeMap<String, String> {
    [("template".to_owned(), template.to_owned())].into()
}

fn offered(value: &str, trusted: bool) -> Vec<ExternalCandidate> {
    vec![ExternalCandidate {
        value: value.into(),
        probability: 0.97,
        trusted,
    }]
}

#[test]
fn a_held_record_asks_only_where_the_attribute_says_so() {
    for ask in [false, true] {
        let schema = schema(ask);
        let decider = decider(&schema);
        let values = known("mixed");
        let held = decider.answer_one_with(&Lookup::new(&schema, "level", &values), &mut |_| {});
        assert!(held.caught && !held.answered());
        assert_eq!(held.needs_external.is_some(), ask);

        let values = known("new");
        let new = decider.answer_one_with(&Lookup::new(&schema, "level", &values), &mut |_| {});
        assert!(!new.caught);
        assert!(new.needs_external.is_some());
    }
}

#[test]
fn a_trusted_judgement_answers_a_held_record_and_an_untrusted_one_follows_what_was_settled() {
    let values = known("mixed");

    let off = schema(false);
    let left = decider(&off).offer_external(
        &Lookup::new(&off, "level", &values),
        &offered("middle", true),
    );
    assert!(!left.answered());
    assert!(left.candidates.iter().all(|c| c.source != Source::External));

    let on = schema(true);
    let decider = decider(&on);
    let q = Lookup::new(&on, "level", &values);
    let trusted = decider.offer_external(&q, &offered("middle", true));
    assert!(trusted.answered() && trusted.caught);
    assert_eq!(trusted.candidates[0].value, "middle");

    let guess = decider.offer_external(&q, &offered("middle", false));
    assert!(!guess.answered());
    assert_eq!(guess.candidates[0].source, Source::KeyMemory);
    assert_eq!(guess.candidates.last().unwrap().value, "middle");
}

#[test]
fn asking_where_held_needs_a_value_to_catch() {
    let mut level = Attribute::new("level", AttributeRole::Decided);
    level.ask_when_caught = true;
    assert!(Schema::new("log", vec![level]).is_err());
}

fn at_least(target_precision: f64) -> Choice<'static> {
    Choice {
        target_precision,
        minimum_answered: 30,
        counting: None,
        uncounted_batches: &[],
    }
}

fn case(i: usize, score: f64, value: &str, settled: &str) -> JudgedDecision {
    JudgedDecision {
        id: format!("c{i:05}"),
        settled_at: i as i64,
        score: Some(score),
        value: Some(value.into()),
        settled: settled.into(),
        weight: 1.0,
    }
}

/// A judge right 19 times in 20 that calls the rare value the common one whenever its score is under 0.8.
fn missing_the_rare() -> Vec<JudgedDecision> {
    (0..4_000)
        .map(|i| {
            let score = 0.5 + 0.5 * ((i * 37 % 1_000) as f64 / 1_000.0);
            match (i % 20 == 0, score >= 0.8) {
                (true, true) => case(i, score, "high", "high"),
                (true, false) => case(i, score, "low", "high"),
                _ => case(i, score, "low", "low"),
            }
        })
        .collect()
}

#[test]
fn the_ceiling_on_missed_values_raises_a_threshold_precision_alone_would_accept() {
    let decisions = missing_the_rare();
    let catch = ["high".to_owned()];
    let choice = at_least(0.9);
    let found = select_held_threshold(&catch, &decisions, choice, 0.05);

    let alone = found.precision.chosen.as_ref().unwrap();
    let chosen = found.chosen.as_ref().unwrap();
    assert!(alone.threshold < 0.6);
    assert!(chosen.threshold > 0.7 && chosen.threshold <= 0.8);
    assert_eq!(Some(chosen.threshold), found.miss_threshold);
    assert!(chosen.precision >= 0.9 && chosen.answered < alone.answered);
    assert!(found.missed.unwrap() <= found.miss_promise.unwrap());
    assert!(found.miss_promise.unwrap() <= 0.05);
    assert_eq!(found.effective_to_catch, 200.0);

    // A ceiling that does not bind leaves the choice for precision as it is.
    let loose = select_held_threshold(&catch, &decisions, choice, 0.99);
    assert_eq!(loose.chosen, loose.precision.chosen);
}

#[test]
fn with_too_few_values_to_catch_nothing_stands_however_precise_the_judge() {
    let catch = ["high".to_owned()];
    let choice = at_least(0.9);
    let with = |rare: usize| {
        let decisions: Vec<_> = (0..2_000)
            .map(|i| {
                let value = if i < rare { "high" } else { "low" };
                case(i, 0.9, value, value)
            })
            .collect();
        select_held_threshold(&catch, &decisions, choice, 0.05)
    };
    assert!(with(0).chosen.is_none());
    let few = with(51);
    assert!(few.precision.chosen.is_some() && few.chosen.is_none() && few.miss_threshold.is_none());
    assert_eq!(with(52).missed, Some(0.0));
}

#[test]
fn one_value_to_catch_given_for_another_is_wrong_and_not_missed() {
    let catch = ["high".to_owned(), "critical".to_owned()];
    let decisions: Vec<_> = (0..1_000)
        .map(|i| match i % 20 {
            0 => case(i, 0.9, "high", "critical"),
            1 => case(i, 0.9, "high", "high"),
            _ => case(i, 0.9, "low", "low"),
        })
        .collect();
    let choice = at_least(0.9);
    let found = select_held_threshold(&catch, &decisions, choice, 0.05);
    assert_eq!(found.missed, Some(0.0));
    assert!((found.chosen.unwrap().precision - 0.95).abs() < 1e-12);
}

#[test]
fn checks_count_toward_the_share_missed_by_what_they_stand_for() {
    let catch = ["high".to_owned()];
    let mut decisions: Vec<_> = (0..400)
        .map(|i| {
            let value = if i % 2 == 0 { "high" } else { "low" };
            case(i, 0.9, value, value)
        })
        .collect();
    let choice = at_least(0.5);
    decisions.push(case(400, 0.9, "low", "high"));
    let once = select_held_threshold(&catch, &decisions, choice, 0.5);
    decisions[400].weight = 10.0;
    let check = select_held_threshold(&catch, &decisions, choice, 0.5);
    assert!((once.missed.unwrap() - 1.0 / 201.0).abs() < 1e-12);
    assert!((check.missed.unwrap() - 10.0 / 210.0).abs() < 1e-12);
    assert!(check.effective_to_catch < once.effective_to_catch);
}

#[test]
fn the_held_decisions_are_those_made_after_a_value_to_catch_came_under_the_key() {
    let judged = |id: usize, template: &str, shown: &str, settled: &str| {
        let mut r = line(id, template, settled);
        r.settlements = [("level".to_owned(), SettlementKind::Correct)].into();
        r.suggested = [("level".to_owned(), shown.to_owned())].into();
        r.sources = [("level".to_owned(), Source::External)].into();
        r.scores = [("level".to_owned(), 0.7)].into();
        r
    };
    let records = vec![
        judged(1, "mixed", "low", "high"), // the first of its key: nothing held it back
        judged(2, "mixed", "low", "high"),
        judged(3, "calm", "low", "low"),
        judged(4, "mixed", "low", "low"),
        line(5, "mixed", "low"), // settled without the judge
    ];
    let held = held_decisions(&mut KeyMemory::default(), &schema(true), "level", &records);
    let ids: Vec<&str> = held.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["r0002", "r0004"]);
    assert_eq!(held[0].value.as_deref(), Some("low"));
    assert_eq!(held[0].settled, "high");
}

#[test]
fn the_precision_side_is_the_choice_for_scores() {
    let decisions = missing_the_rare();
    let choice = at_least(0.97);
    let scored: Vec<_> = decisions
        .iter()
        .map(|d| {
            gil::replay::ScoredDecision::new(
                d.id.clone(),
                d.settled_at,
                d.score,
                d.value.as_ref() == Some(&d.settled),
            )
        })
        .collect();
    let found = select_held_threshold(&["high".to_owned()], &decisions, choice, 0.05);
    assert_eq!(found.precision, select_score_threshold(&scored, choice));
}
