//! How far a replay came toward the fewest answers a threshold may rest on — told whether or not any threshold reaches
//! them, in the unit the minimum is judged on (effective answers), not as a raw count.

use gil::replay::{Choice, ScoredDecision, select_score_threshold};

fn choice(minimum_answered: usize) -> Choice<'static> {
    Choice {
        target_precision: 0.5,
        minimum_answered,
        counting: None,
        uncounted_batches: &[],
    }
}

fn decision(n: i64, score: f64, right: bool, weight: f64) -> ScoredDecision {
    let mut decision = ScoredDecision::new(format!("case-{n:03}"), n, Some(score), right);
    decision.weight = weight;
    decision
}

/// `answers` decisions of weight one, each scored a little higher than the last.
fn plain(answers: usize) -> Vec<ScoredDecision> {
    (0..answers)
        .map(|i| decision(i as i64, 0.5 + i as f64 / 100.0, true, 1.0))
        .collect()
}

#[test]
fn without_checks_the_effective_answers_are_the_answers_even_below_the_minimum() {
    let replay = select_score_threshold(&plain(4), choice(10));

    assert_eq!(replay.chosen, None);
    assert_eq!(replay.most_precise, None);
    assert_eq!(replay.candidates, 4);
    let reach = replay.reach.expect("four answers came this far");
    assert_eq!(reach.answered_weight, 4.0);
    assert!((reach.effective_answered - 4.0).abs() < 1e-9);
}

#[test]
fn a_check_among_the_answers_counts_as_far_fewer_than_one_answer_toward_the_minimum() {
    // Nine answers of weight one and a check drawn one time in twenty: ten answers, but they are worth
    // (9 + 20)² / (9 + 20²) ≈ 2.06 independent ones — short of a minimum of ten, which the raw count would pass.
    let mut decisions = plain(9);
    decisions.push(decision(9, 0.9, true, 20.0));
    let replay = select_score_threshold(&decisions, choice(10));

    assert_eq!(replay.candidates, 10);
    assert_eq!(replay.chosen, None);
    let reach = replay.reach.expect("ten answers came this far");
    assert_eq!(reach.answered_weight, 29.0);
    assert!((reach.effective_answered - 29.0 * 29.0 / 409.0).abs() < 1e-9);
    assert!(reach.effective_answered < 10.0);
}

#[test]
fn a_replay_that_chose_a_threshold_reports_the_reach_of_every_answer_not_of_the_threshold() {
    // All the answers are right, so the chosen threshold is the lowest score that gathers the minimum of three.
    let replay = select_score_threshold(&plain(5), choice(3));

    let chosen = replay
        .chosen
        .expect("five right answers reach a minimum of three");
    let reach = replay.reach.expect("five answers came this far");
    assert!((reach.effective_answered - 5.0).abs() < 1e-9);
    // Choosing stops at the lowest score that holds the target; the reach never changes what is chosen.
    assert!(chosen.effective_answered >= 3.0);
    assert!(chosen.effective_answered <= reach.effective_answered);
}

#[test]
fn a_replay_that_found_no_candidate_has_no_reach() {
    let none = vec![ScoredDecision::new("case-000".to_owned(), 0, None, false)];
    let replay = select_score_threshold(&none, choice(3));
    assert_eq!(replay.candidates, 0);
    assert_eq!(replay.reach, None);

    assert_eq!(select_score_threshold(&[], choice(3)).reach, None);
}

#[cfg(feature = "serde")]
#[test]
fn a_replay_saved_before_the_reach_existed_reads_as_having_none() {
    let replay = select_score_threshold(&plain(4), choice(10));
    let mut saved = serde_json::to_value(&replay).expect("a replay writes");
    saved
        .as_object_mut()
        .expect("a replay is an object")
        .remove("reach");

    let read: gil::replay::ThresholdReplay =
        serde_json::from_value(saved).expect("an older replay reads");
    assert_eq!(read.reach, None);
    assert_eq!(read.candidates, 4);
}
