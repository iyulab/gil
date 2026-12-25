//! Chooses a decided attribute's key threshold by replaying settled records: each record, in settlement order, is asked
//! about with the values that had arrived before the attribute, against a key memory holding the records settled before
//! it, then remembered. Precision is fitted as a non-decreasing function of the score, and the threshold is the lowest
//! score down to which every fitted band of answers meets the target precision.
//!
//! Every sum here is taken in a fixed order — the same operations on the same operands — so the numbers come out the
//! same to the bit on every run and every platform.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::decision_record::{CoarseLook, DecisionRecord, KeyLook, SimilarLook, TypedLook};
use crate::key_memory::{First, KeyMemory, Lookup};
use crate::lexical_memory::LexicalMemory;
use crate::schema::{Attribute, AttributeRole, Record, Schema, SettlementKind};
use crate::{coarse_groups, similar_vote, text};

/// How many of the latest records replayed [`ThresholdChoice::promise`] is taken over — every record in settlement
/// order counts, whether or not it was asked about: a value the application filled ([`SettlementKind::Fill`]) and a
/// record that does not name the attribute are each one place, like any other. The window is the stream's recency, not a
/// count of the attribute's own lookups, so an attribute settled on one record in two is judged on about half as many
/// answers as one settled on every record, and the promise says so through its interval.
pub const RECENT_RECORDS: usize = 5_000;

/// How many standard errors below the measured precision [`ThresholdRule::Pooled`] holds the target at. More than the one
/// [`ThresholdChoice::promise`] is lowered by: at one, thin attributes answered on a few hundred lookups fell below the
/// target in replays the rule had not been chosen on; at this many none did.
pub const POOLED_STANDARD_ERRORS: f64 = 1.645;

/// How many of the attribute's latest lookups [`ThresholdRule::Pooled`] chooses on, at the least.
pub const POOLED_RECENT_LOOKUPS: usize = 5_000;

/// How many answers, under the attribute's thresholds as they stand, [`ThresholdRule::Pooled`] reaches back for when its
/// latest lookups hold fewer — an attribute answered rarely has too few in them to rest a pooled precision on.
pub const POOLED_RECENT_ANSWERS: usize = 1_000;

/// How many key scores [`ThresholdRule::Pooled`] tries as thresholds, at most, besides none.
const POOLED_KEY_CANDIDATES: usize = 200;

/// How many times [`BatchCheck`] splits the latest records in two, each split chosen on one half and counted on the other,
/// both ways.
pub const BATCH_SPLITS: usize = 20;

/// The seed of [`BatchCheck`]'s splits, so the same records split the same way on every run.
const BATCH_SEED: u64 = 0x6769_6c5f_6261_7463;

/// How [`select_layers`] chooses an attribute's two thresholds ([`LayerOptions::rule`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ThresholdRule {
    /// Each layer on its own: the lowest threshold down to which every band of its answers meets the target precision.
    /// No band of weak answers is admitted on the strength of good ones above it, so the attribute answers less than it
    /// could while keeping its promise. The default.
    #[default]
    EveryBand,
    /// The two thresholds together, as the pair that answers the most of the attribute's latest lookups while the
    /// precision of all those answers taken together stays at or above the target at the low end of its Wilson score
    /// interval at [`POOLED_STANDARD_ERRORS`] standard errors — a promise about the answers on average, not about every
    /// band of them. The lookups are the attribute's latest [`POOLED_RECENT_LOOKUPS`], reaching further back while the
    /// attribute's thresholds as they stand would have answered fewer than [`POOLED_RECENT_ANSWERS`] of them. In eight
    /// forward replays on seven public collections, each on records the rule was not tuned on, it kept a 0.8 target
    /// every time and answered 1.10–1.80 times as often as [`ThresholdRule::EveryBand`], 1.55 in the middle. Some bands
    /// of its answers fall below the target where others are above it: choose it when the target is a share of all
    /// answers, not a floor under each kind of answer.
    Pooled,
}

/// What a threshold is chosen for — the target precision, the fewest answers it may rest on, and which settlements count.
#[derive(Clone, Copy, Debug)]
pub struct Choice<'a> {
    /// The precision every band of answers down to the threshold must meet, in (0, 1].
    ///
    /// It follows from what a wrong answer costs: where a wrong answer costs ρ times a value entered with no
    /// suggestion, answering pays only above a precision of `1 - 1/ρ` (0.9 when a wrong value costs ten entries) —
    /// a lower target lets a threshold keep its promise and still cost more than asking.
    pub target_precision: f64,
    /// The fewest independent answers a threshold may rest on, at least 1.
    pub minimum_answered: usize,
    /// The kinds of settlement whose lookups are counted — `None` counts every settlement, including those not known.
    pub counting: Option<&'a [SettlementKind]>,
    /// Experimental. The batches ([`Record::batch`]) whose settlements are replayed into memory but not counted — not asked
    /// about, so no threshold or promise rests on them. For history loaded from another system in bulk, whose records
    /// carry no settlement order: the memory learns from it, and the thresholds are chosen on the records settled since.
    /// A record that names none is never left out by this. Empty counts every batch, as before. Which batches are left out
    /// is the source of a record, not how it was settled, so it leaves `counting` alone: records from other batches with
    /// the same kind of settlement still count.
    pub uncounted_batches: &'a [String],
}

/// What a replay counts: the kinds of settlement and, besides them, the batches left out.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counted<'a> {
    pub(crate) kinds: Option<&'a [SettlementKind]>,
    pub(crate) uncounted_batches: &'a [String],
}

impl Counted<'_> {
    /// Whether `record` is of a batch left out: replayed into memory, not asked about.
    pub(crate) fn leaves_out(&self, record: &Record) -> bool {
        record
            .batch
            .as_ref()
            .is_some_and(|batch| self.uncounted_batches.contains(batch))
    }
}

impl<'a> Choice<'a> {
    pub(crate) fn counted(&self) -> Counted<'a> {
        Counted {
            kinds: self.counting,
            uncounted_batches: self.uncounted_batches,
        }
    }
}

impl Choice<'_> {
    /// Whether a threshold can be chosen for this: why not, when `target_precision` is outside (0, 1] or
    /// `minimum_answered` is 0. The selections panic on what this refuses; a host that takes the numbers from its
    /// configuration can ask first.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(self.target_precision > 0.0 && self.target_precision <= 1.0) {
            return Err("target_precision must be in (0, 1]");
        }
        if self.minimum_answered < 1 {
            return Err("minimum_answered must be at least 1");
        }
        Ok(())
    }

    /// Asserts that a threshold can be chosen for this.
    ///
    /// # Panics
    /// When [`Choice::validate`] refuses it.
    pub(crate) fn check(&self) {
        if let Err(reason) = self.validate() {
            panic!("{reason}");
        }
    }
}

/// A threshold chosen for one memory layer of an attribute, and how it did on the replay it was chosen on. A checked value
/// ([`SettlementKind::Check`]) counts as one ÷ its draw probability lookups, so `precision` and `answer_rate` are
/// weighted, while `answered` and `lookups` count the lookups made.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ThresholdChoice {
    /// The lowest score down to which every band of answers met the target precision.
    pub threshold: f64,
    /// The share of answers at or above the threshold that matched the settled value.
    pub precision: f64,
    /// The share of lookups answered at or above the threshold.
    pub answer_rate: f64,
    /// How many lookups were answered.
    pub answered: usize,
    /// How many lookups the replay made.
    pub lookups: usize,
    /// The answers with their weights.
    pub answered_weight: f64,
    /// How many independent answers the weighted precision is worth: the squared sum of the weights over the sum of
    /// their squares.
    pub effective_answered: f64,
    /// For the similar record layer only; always `None` for the key layer.
    pub similarity_floor: Option<f64>,
    /// The precision to expect of the next answers: the precision of the answers at or above the threshold among the
    /// latest [`RECENT_RECORDS`] records replayed (or `precision` when those are worth fewer than the minimum number
    /// of answers), lowered to the bottom of its Wilson score interval at one standard error, then by `optimism`.
    pub promise: f64,
    /// How many independent answers `promise` is worth.
    pub promise_answered: f64,
    /// How much `promise` was lowered because a threshold picked for doing well on some answers does less well on the
    /// next ones. The choice is made again at points along the same history, each time on the answers before it, and the
    /// promise it would have made then is held against the answers that came next: what those promises were too high by on
    /// average, over the answers of the latest [`RECENT_RECORDS`] records; 0 when they were not. An attribute answered
    /// often has next to none; one answered rarely can have several points. 0 for `most_precise`, for
    /// [`ThresholdRule::Pooled`], and in a replay saved before this field existed.
    #[cfg_attr(feature = "serde", serde(default))]
    pub optimism: f64,
}

impl ThresholdChoice {
    /// The choice with its promise lowered by `optimism` in place of what it was lowered by.
    fn less(self, optimism: f64) -> Self {
        Self {
            promise: (self.promise + self.optimism - optimism).max(0.0),
            optimism,
            ..self
        }
    }
}

/// How the key layer did under one key: the lookups whose best value this key backed most strongly, and how the chosen
/// threshold treated them.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyState {
    /// The key, as a suggestion's evidence names it — `attribute: value`.
    pub key: String,
    /// How many lookups this key backed the best value of.
    pub lookups: usize,
    /// How many of them the chosen threshold answered; 0 when none was chosen.
    pub answered: usize,
    /// The share of those answers that matched, weighted; `None` when none was answered.
    pub precision: Option<f64>,
    /// Whether the chosen threshold answered this key's latest lookup.
    pub answering: bool,
    /// The answers with their weights.
    pub answered_weight: f64,
    /// How many independent answers `precision` is worth.
    pub effective_answered: f64,
}

/// Why a replay chose no threshold — what [`ThresholdReplay::absence`] says when `chosen` is `None`. A layer with no
/// threshold gives no answer, so this is also why it abstains whatever it is asked: the first cause that holds, in the
/// order of the variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Absence {
    /// No lookup reached the layer: no settled record was counted, the memory held nothing when each was settled, or — for
    /// the memory layer — the key layer's threshold answered every lookup.
    NothingToReplay,
    /// Lookups were made, but none found a candidate at any score.
    NoCandidate,
    /// Candidates were found, but even taken at the lowest score their answers are worth fewer than the fewest answers a
    /// threshold may rest on ([`Choice::minimum_answered`]).
    TooFewAnswers,
    /// Answers enough to rest a threshold on were found, but none was chosen: down to the highest score that gathers them,
    /// some band of answers fell short of [`Choice::target_precision`] — or, under a [`ThresholdRule`] other than
    /// `EveryBand`, the rule took none.
    TargetNotMet,
}

/// What replaying settled records found for one memory layer of an attribute.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct ThresholdReplay {
    /// The lowest threshold down to which every band of answers met the target precision; `None` when none does.
    pub chosen: Option<ThresholdChoice>,
    /// Why `chosen` is `None`; `None` when a threshold was chosen. A replay saved before this field existed reads as
    /// `None` whatever it chose.
    #[cfg_attr(feature = "serde", serde(default))]
    pub absence: Option<Absence>,
    /// The highest threshold that gathers at least the minimum number of answers; `None` when no score does.
    pub most_precise: Option<ThresholdChoice>,
    /// How many lookups the replay made.
    pub lookups: usize,
    /// How many of them found a candidate at any score.
    pub candidates: usize,
    /// How far the answers came toward [`Choice::minimum_answered`], taken at the lowest score, where every candidate
    /// answers — reported whether or not any threshold reaches the minimum. `None` when no lookup found a candidate, and
    /// for a replay saved before this field existed.
    #[cfg_attr(feature = "serde", serde(default))]
    pub reach: Option<Reach>,
    /// For the key layer of an attribute that takes one value, the state under each key that backed a best value, most
    /// lookups first, then by key in scalar order.
    pub keys: Option<Vec<KeyState>>,
}

/// What every answer a replay found is worth, taken together — the amount the fewest answers a threshold may rest on
/// ([`Choice::minimum_answered`]) is judged against. Of the answers' raw count only [`ThresholdReplay::candidates`] says;
/// a raw count is not this, because a case drawn for a check counts as many decisions as its draw probability is small.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Reach {
    /// How many decisions the answers count as together.
    pub answered_weight: f64,
    /// How many independent answers they are worth, `answered_weight² ÷ Σ weight²`: the answer count when every answer
    /// weighs the same, fewer when a few weigh far more. The unit the minimum is judged in.
    pub effective_answered: f64,
}

impl ThresholdReplay {
    /// This replay with its `absence` read from what it found: why `chosen` is `None`, or `None` when it is not. Every
    /// place that settles `chosen` ends here, so the two cannot disagree.
    pub(crate) fn explained(self) -> Self {
        let absence = if self.chosen.is_some() {
            None
        } else if self.lookups == 0 {
            Some(Absence::NothingToReplay)
        } else if self.candidates == 0 {
            Some(Absence::NoCandidate)
        } else if self.most_precise.is_none() {
            Some(Absence::TooFewAnswers)
        } else {
            Some(Absence::TargetNotMet)
        };
        Self { absence, ..self }
    }
}

/// One answer the layer would give at some threshold: its score, whether it matched, how many decisions it counts as,
/// the place of its record in settlement order (from 1, counting every record), the key that backed it most
/// strongly, whether a value the attribute must not miss held the key layer back from it, and whether it would miss one: such
/// a value was settled and the answer is none of them.
#[derive(Clone, Debug)]
struct Answer {
    score: f64,
    correct: bool,
    weight: f64,
    order: usize,
    key: Option<String>,
    caught: bool,
    missed: bool,
}

/// A band of answers the fit pooled: its lowest score, how many answers, their weight, the weight of the right ones, and
/// the sum of the squared weights.
#[derive(Clone, Copy, Debug)]
struct Block {
    lowest: f64,
    count: usize,
    weight: f64,
    correct: f64,
    squares: f64,
}

impl Block {
    fn precision(&self) -> f64 {
        self.correct / self.weight
    }
}

/// Chooses `attribute`'s key threshold by replaying `records` through `memory`, which must be empty and configured as the
/// one in use. Records are replayed in settlement order (then by id in scalar order), each without its earlier version
/// as evidence; a value the application filled is neither asked about nor remembered. `counting` names the kinds of
/// settlement whose lookups are counted — `None` counts every settlement, including those not known.
///
/// An attribute that takes several values trusts each value on its own score, so every value offered under the keys counts,
/// right when it is one of the settled values not yet chosen. A person picks such values one after another, and those
/// chosen are evidence for the rest, so each record is asked about once with none of its values chosen, then again
/// after each but the last is chosen, in [`pick_order`]. `lookups` then counts the values sought, and the replay carries
/// no state under each key.
///
/// # Panics
/// When `target_precision` is outside (0, 1], `minimum_answered` is 0, or the attribute is not decided.
pub fn select_key_threshold(
    memory: &mut KeyMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
) -> ThresholdReplay {
    key_answers(memory, schema, attribute, records, choice).fit(choice)
}

/// What asking the key layer about each record of a history found, before any threshold is chosen.
struct KeyAnswers {
    answers: Vec<Answer>,
    /// The places of the records asked about, in order.
    asked: Vec<usize>,
    lookups: usize,
    lookup_weight: f64,
    latest: usize,
    multiple: bool,
}

impl KeyAnswers {
    fn fit(&self, choice: Choice) -> ThresholdReplay {
        let uncaught: Vec<Answer> = self.answers.iter().filter(|m| !m.caught).cloned().collect();
        let replay = fit_recent(
            &uncaught,
            self.lookups,
            self.lookup_weight,
            self.latest,
            choice.target_precision,
            choice.minimum_answered,
        );
        if self.multiple {
            replay
        } else {
            with_keys(replay, &self.answers)
        }
    }
}

/// The replay [`select_key_threshold`] chooses on.
fn key_answers(
    memory: &mut KeyMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
) -> KeyAnswers {
    choice.check();
    let definition = schema.attribute(attribute);
    assert!(
        definition.role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    let multiple = definition.multiple;
    let must_catch = definition.must_catch.as_deref().unwrap_or_default();

    let ordered = in_settlement_order(records);

    let mut places: Vec<usize> = Vec::new();
    let mut matches: Vec<Answer> = Vec::new();
    let (mut lookups, mut lookup_weight, mut order) = (0_usize, 0.0_f64, 0_usize);
    for record in &ordered {
        order += 1;
        let settled_set = if multiple {
            pick_order(record, attribute)
        } else {
            Vec::new()
        };
        let settled = record.values.get(attribute);
        let nothing_settled = if multiple {
            settled_set.is_empty()
        } else {
            settled.is_none()
        };
        if nothing_settled {
            continue;
        }

        memory.remove(schema.name(), &record.id); // a record settled again is not its own evidence
        let weight = weight(record, attribute, choice.counted());
        if memory.count(schema.name()) > 0 && weight > 0.0 {
            places.push(order);
            let before = arrived(schema, record, attribute, &record.values);
            let before_sets = arrived(schema, record, attribute, &record.sets);
            let asked = Lookup::new(schema, attribute, &before).sets(&before_sets);
            if let Some(settled) = settled.filter(|_| !multiple) {
                lookups += 1;
                lookup_weight += weight;
                if let Some(first) = memory.first(&asked, settled) {
                    let missed = must_catch.contains(settled) && !must_catch.contains(&first.value);
                    matches.push(Answer {
                        score: first.score,
                        correct: first.matches,
                        weight,
                        order,
                        key: Some(first.key),
                        caught: first.caught,
                        missed,
                    });
                }
            } else {
                for chosen in 0..settled_set.len() {
                    let mut sets = before_sets.clone();
                    sets.insert(attribute.to_owned(), settled_set[..chosen].to_vec());
                    let mut sought: Vec<&String> = settled_set[chosen..].iter().collect();
                    sought.sort();
                    sought.dedup();
                    lookups += sought.len();
                    lookup_weight += sought.len() as f64 * weight;
                    for (value, score) in memory.scored(&asked.sets(&sets)) {
                        matches.push(Answer {
                            score,
                            correct: sought.contains(&&value),
                            weight,
                            order,
                            key: None,
                            caught: false,
                            missed: false,
                        });
                    }
                }
            }
        }

        memory.put_for(schema, record, attribute);
    }

    KeyAnswers {
        answers: matches,
        asked: places,
        lookups,
        lookup_weight,
        latest: order,
        multiple,
    }
}

/// A set attribute's settled values, once each, in the order a replay supposes they were picked: by the 64-bit FNV-1a hash
/// of the UTF-8 of the record id, U+001F and the value, then in scalar order — so it depends neither on the order the
/// values are listed in nor on their scalar order.
pub fn pick_order(record: &Record, attribute: &str) -> Vec<String> {
    let mut values: Vec<&String> = Vec::new();
    for value in record.sets.get(attribute).into_iter().flatten() {
        if !values.contains(&value) {
            values.push(value);
        }
    }
    let mut keyed: Vec<(u64, &String)> = values
        .into_iter()
        .map(|v| (fnv1a(&format!("{}\u{1f}{v}", record.id)), v))
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    keyed.into_iter().map(|(_, v)| v.clone()).collect()
}

/// A stable 64-bit FNV-1a hash of the text's UTF-8 bytes.
pub(crate) fn fnv1a(text: &str) -> u64 {
    text.bytes()
        .fold(14_695_981_039_346_656_037_u64, |hash, b| {
            (hash ^ u64::from(b)).wrapping_mul(1_099_511_628_211)
        })
}

/// How many decisions the attribute's settlement in the record counts as: none when its kind is not counted (every kind is
/// when none are named), one ÷ the draw probability for a check, one otherwise.
/// The replays a single-valued attribute's typed key thresholds are chosen on, one per length typed, shortest first.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TypedKeyThresholds {
    pub by_length: Vec<ThresholdReplay>,
}

impl TypedKeyThresholds {
    /// The thresholds to set as the attribute's typed key thresholds: each replay's chosen one, `None` where none was.
    pub fn thresholds(&self) -> Vec<Option<f64>> {
        self.by_length
            .iter()
            .map(|r| r.chosen.as_ref().map(|c| c.threshold))
            .collect()
    }
}

/// One record of a typed replay: its settled value, the key layer's best value with none of it typed and with each
/// length typed, and what the thresholds chosen so far claimed for it.
struct Asked {
    settled: String,
    best: Vec<Option<(f64, String)>>,
    weight: f64,
    order: usize,
    right: bool,
    wrong: Vec<String>,
}

impl Asked {
    /// Records the claim a threshold makes on the best value, if its score reaches it.
    fn claim(&mut self, length: usize, threshold: Option<f64>) {
        let Some((score, value)) = &self.best[length] else {
            return;
        };
        if !threshold.is_some_and(|t| *score >= t) {
            return;
        }

        if *value == self.settled {
            self.right = true;
        } else {
            self.wrong.push(value.clone());
        }
    }

    /// Whether a wrong claim is still led to with `length` characters of the settled value typed.
    fn holds(&self, length: usize) -> bool {
        let typed = text::prefix(&self.settled, length);
        self.wrong
            .iter()
            .any(|v| crate::key_memory::begins(v, Some(typed)))
    }
}

/// Chooses a single-valued attribute's typed key thresholds — for one, two, … up to `longest` characters of its value
/// typed. Replays the records in settlement order as [`select_key_threshold`] does, asking the key memory for the
/// best value that begins with each length of the settled value. A value trusted with fewer characters typed is one
/// claim, kept while the typed text still leads to it: a record so answered rightly needs no more typing, one
/// answered wrongly by a value the next characters still lead to is not among the records a longer threshold is
/// chosen on until the typing has left that value behind. Each length's threshold is chosen on the records left.
///
/// # Panics
/// When `target_precision` is outside (0, 1], `minimum_answered` or `longest` is 0, or the attribute is not decided or
/// takes several values.
pub fn select_typed_key_thresholds(
    memory: &mut KeyMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
    longest: usize,
) -> TypedKeyThresholds {
    select_typed_key_thresholds_with(
        memory,
        schema,
        attribute,
        records,
        choice,
        longest,
        &mut |_| {},
    )
}

/// As [`select_typed_key_thresholds`], handing `sink` the decision record of every record the replay asks about, in
/// settlement order — the key layer's best value at each typed length ([`DecisionRecord::typed`]).
///
/// # Panics
/// As [`select_typed_key_thresholds`].
pub fn select_typed_key_thresholds_with(
    memory: &mut KeyMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
    longest: usize,
    sink: &mut dyn FnMut(&DecisionRecord),
) -> TypedKeyThresholds {
    choice.check();
    assert!(longest >= 1, "longest must be at least 1");
    let definition = schema.attribute(attribute);
    assert!(
        definition.role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    assert!(
        !definition.multiple,
        "'{attribute}' takes several values; typed key thresholds are for an attribute that takes one"
    );

    let ordered = in_settlement_order(records);
    let mut asked: Vec<Asked> = Vec::new();
    let mut order = 0;
    for record in &ordered {
        order += 1;
        let Some(settled) = record.values.get(attribute) else {
            continue;
        };

        memory.remove(schema.name(), &record.id); // a record settled again is not its own evidence
        let weight = weight(record, attribute, choice.counted());
        if memory.count(schema.name()) > 0 && weight > 0.0 {
            let before = arrived(schema, record, attribute, &record.values);
            let before_sets = arrived(schema, record, attribute, &record.sets);
            let best = memory.typed(
                &Lookup::new(schema, attribute, &before).sets(&before_sets),
                settled,
                longest,
            );
            sink(&DecisionRecord {
                record: record.id.clone(),
                attribute: attribute.to_owned(),
                order: Some(order as u64),
                weight,
                key: None,
                similar: None,
                coarse: None,
                typed: Some(
                    best.iter()
                        .map(|b| {
                            b.as_ref().map(|(strength, value)| TypedLook {
                                strength: *strength,
                                value: value.clone(),
                                correct: value == settled,
                            })
                        })
                        .collect(),
                ),
                answered: None,
                settled: Some(settled.clone()),
                settlement: record.settlements.get(attribute).copied(),
                probability: record.probabilities.get(attribute).copied(),
            });
            asked.push(Asked {
                settled: settled.clone(),
                best,
                weight,
                order,
                right: false,
                wrong: Vec::new(),
            });
        }

        memory.put_for(schema, record, attribute);
    }

    for a in &mut asked {
        a.claim(0, definition.key_threshold);
    }

    let mut by_length = Vec::new();
    for length in 1..=longest {
        let reaching: Vec<usize> = (0..asked.len())
            .filter(|&i| {
                let a = &asked[i];
                !a.right && a.best.len() > length && !a.holds(length)
            })
            .collect();
        let matches: Vec<Answer> = reaching
            .iter()
            .filter_map(|&i| {
                let a = &asked[i];
                a.best[length].as_ref().map(|(score, value)| Answer {
                    score: *score,
                    correct: *value == a.settled,
                    weight: a.weight,
                    order: a.order,
                    key: None,
                    caught: false,
                    missed: false,
                })
            })
            .collect();
        let replay = fit_recent(
            &matches,
            reaching.len(),
            reaching.iter().fold(0.0, |sum, &i| sum + asked[i].weight),
            order,
            choice.target_precision,
            choice.minimum_answered,
        );
        let chosen = replay.chosen.as_ref().map(|c| c.threshold);
        for &i in &reaching {
            asked[i].claim(length, chosen);
        }

        by_length.push(replay);
    }

    TypedKeyThresholds { by_length }
}

/// What `record`'s settlement of `attribute` counts as: 0 when a choice does not count it, one over its probability for a
/// check, 1 otherwise.
pub(crate) fn weight(record: &Record, attribute: &str, counted: Counted) -> f64 {
    let kind = record.settlements.get(attribute).copied();
    if kind == Some(SettlementKind::Picked) {
        return 0.0; // picked by a rule, not drawn: never counted, whatever `counting` says
    }
    if let Some(counting) = counted.kinds
        && !kind.is_some_and(|k| counting.contains(&k))
    {
        return 0.0;
    }
    if counted.leaves_out(record) {
        return 0.0;
    }

    match kind {
        Some(SettlementKind::Check) => record.check_weight(attribute).unwrap_or(0.0),
        _ => 1.0,
    }
}

/// The record's values that had arrived before `attribute` was settled — what its last suggestion was made from. With no
/// arrival order, the observed values count as there from the start and the decided ones as settled in the schema's order;
/// with one, an attribute it leaves out counts as there from the start.
fn arrived<T: Clone>(
    schema: &Schema,
    record: &Record,
    attribute: &str,
    values: &BTreeMap<String, T>,
) -> BTreeMap<String, T> {
    let rank = |name: &str| -> i64 {
        if let Some(arrival) = &record.arrival {
            return match arrival.iter().position(|n| n == name) {
                Some(at) => at as i64,
                None if name == attribute => i64::MAX,
                None => -1,
            };
        }

        // A value of no attribute of the schema is no evidence anyway.
        match schema.attributes().iter().position(|f| f.name == name) {
            Some(index) if schema.attributes()[index].role != AttributeRole::Observed => {
                index as i64
            }
            _ => -1,
        }
    };

    let own = rank(attribute);
    values
        .iter()
        .filter(|(name, _)| name.as_str() != attribute && rank(name) < own)
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// [`fit`], then each choice's promise over the answers among the latest [`RECENT_RECORDS`] records of `latest`, the chosen
/// one's less its [`ThresholdChoice::optimism`].
fn fit_recent(
    matches: &[Answer],
    lookups: usize,
    lookup_weight: f64,
    latest: usize,
    target_precision: f64,
    minimum_answered: usize,
) -> ThresholdReplay {
    let replay = fit(
        matches,
        lookups,
        lookup_weight,
        target_precision,
        minimum_answered,
    );
    let chosen = promised(replay.chosen, matches, latest, minimum_answered).map(|chosen| {
        let mut asked: Vec<usize> = matches.iter().map(|m| m.order).collect();
        asked.dedup();
        let optimism = optimism(&asked, latest, minimum_answered, |at| {
            let before = &matches[..matches.partition_point(|m| m.order <= at)];
            let chosen = fit(before, 0, 1.0, target_precision, minimum_answered).chosen;
            promised(chosen, before, at, minimum_answered).map(|chosen| (matches, chosen))
        });
        chosen.less(optimism)
    });
    ThresholdReplay {
        chosen,
        most_precise: promised(replay.most_precise, matches, latest, minimum_answered),
        ..replay
    }
}

/// How much promises made along a history of `latest` records were too high by. `asked` holds the places of the records the
/// layer was asked about, in order; `choose` gives, for a place in the history, what would have been chosen on the records
/// up to it — the answers in replay order that it answers from, and the threshold with its promise. Chosen again each time
/// the records asked about grow by a tenth, each choice standing until the next, and only for the answers of the latest
/// [`RECENT_RECORDS`] records, as the promise is. Counted in records asked about, not in all: a value the application
/// filled moves nothing.
fn optimism<'a>(
    asked: &[usize],
    latest: usize,
    minimum_answered: usize,
    choose: impl Fn(usize) -> Option<(&'a [Answer], ThresholdChoice)>,
) -> f64 {
    let oldest = latest.saturating_sub(RECENT_RECORDS);
    let (mut weight, mut over) = (0.0_f64, 0.0_f64);
    let mut count = minimum_answered.max(1);
    while count < asked.len() {
        let grown = (count + count.div_ceil(10)).min(asked.len());
        let (from, to) = (asked[count - 1], asked[grown - 1]);
        if to > oldest
            && let Some((answers, chosen)) = choose(from)
        {
            let next = answers.partition_point(|m| m.order <= from.max(oldest));
            for m in answers[next..].iter().take_while(|m| m.order <= to) {
                if !m.caught && m.score >= chosen.threshold {
                    weight += m.weight;
                    over += m.weight * (chosen.promise - if m.correct { 1.0 } else { 0.0 });
                }
            }
        }
        count = grown;
    }
    if weight > 0.0 {
        (over / weight).max(0.0)
    } else {
        0.0
    }
}

/// The choice with its promise, taken over the answers of the latest [`RECENT_RECORDS`] records of `latest`.
fn promised(
    choice: Option<ThresholdChoice>,
    matches: &[Answer],
    latest: usize,
    minimum_answered: usize,
) -> Option<ThresholdChoice> {
    let choice = choice?;
    let (mut weight, mut correct, mut squares) = (0.0_f64, 0.0_f64, 0.0_f64);
    for m in matches.iter().filter(|m| {
        m.order as i64 > latest as i64 - RECENT_RECORDS as i64 && m.score >= choice.threshold
    }) {
        weight += m.weight;
        correct += if m.correct { m.weight } else { 0.0 };
        squares += m.weight * m.weight;
    }

    let effective = if weight > 0.0 {
        weight * weight / squares
    } else {
        0.0
    };
    Some(if effective >= minimum_answered as f64 {
        ThresholdChoice {
            promise: lower(correct / weight, effective),
            promise_answered: effective,
            ..choice
        }
    } else {
        ThresholdChoice {
            promise: lower(choice.precision, choice.effective_answered),
            promise_answered: choice.effective_answered,
            ..choice
        }
    })
}

/// The choice of a given threshold: how the answers at or above it did over the whole replay, and its promise; `None`
/// when none is.
fn at(
    matches: &[Answer],
    lookups: usize,
    lookup_weight: f64,
    latest: usize,
    threshold: f64,
    minimum_answered: usize,
) -> Option<ThresholdChoice> {
    let (mut count, mut weight, mut correct, mut squares) = (0_usize, 0.0_f64, 0.0_f64, 0.0_f64);
    for m in matches.iter().filter(|m| m.score >= threshold) {
        count += 1;
        weight += m.weight;
        correct += if m.correct { m.weight } else { 0.0 };
        squares += m.weight * m.weight;
    }

    if weight <= 0.0 {
        return None;
    }

    promised(
        Some(ThresholdChoice {
            threshold,
            precision: correct / weight,
            answer_rate: weight / lookup_weight,
            answered: count,
            lookups,
            answered_weight: weight,
            effective_answered: weight * weight / squares,
            similarity_floor: None,
            promise: correct / weight,
            promise_answered: count as f64,
            optimism: 0.0,
        }),
        matches,
        latest,
        minimum_answered,
    )
}

/// The lower end of the Wilson score interval at one standard error for a precision measured on `answered` independent
/// answers.
fn lower(precision: f64, answered: f64) -> f64 {
    lower_at(precision, answered, 1.0)
}

/// The lower end of the Wilson score interval at `standard_errors` for a precision measured on `answered` independent
/// answers.
fn lower_at(precision: f64, answered: f64, standard_errors: f64) -> f64 {
    if answered <= 0.0 {
        return precision;
    }

    let z2 = standard_errors * standard_errors;
    let centre = precision + (z2 / (2.0 * answered));
    let margin = standard_errors
        * ((precision * (1.0 - precision) / answered) + (z2 / (4.0 * answered * answered))).sqrt();
    (centre - margin) / (1.0 + (z2 / answered))
}

/// The state under each key that backed a best value: its lookups, and what `replay`'s chosen threshold made of them. A
/// caught lookup is the key's, but never answered.
fn with_keys(replay: ThresholdReplay, answers: &[Answer]) -> ThresholdReplay {
    let threshold = replay.chosen.as_ref().map(|c| c.threshold);
    let answers_it = |a: &Answer| !a.caught && threshold.is_some_and(|t| a.score >= t);

    // Grouped by key in the order the keys first come, each group's answers in replay order.
    let mut groups: Vec<(&str, Vec<&Answer>)> = Vec::new();
    for answer in answers {
        let Some(key) = answer.key.as_deref() else {
            continue;
        };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, group)) => group.push(answer),
            None => groups.push((key, vec![answer])),
        }
    }

    let mut keys: Vec<KeyState> = groups
        .into_iter()
        .map(|(key, group)| {
            let answered: Vec<&Answer> = group.iter().copied().filter(|a| answers_it(a)).collect();
            let weight = answered.iter().fold(0.0, |sum, a| sum + a.weight);
            let squares = answered
                .iter()
                .fold(0.0, |sum, a| sum + a.weight * a.weight);
            let correct = answered
                .iter()
                .filter(|a| a.correct)
                .fold(0.0, |sum, a| sum + a.weight);
            // The latest lookup: the first with the greatest order.
            let latest = group
                .iter()
                .copied()
                .reduce(|best, a| if a.order > best.order { a } else { best })
                .expect("a group has an answer");
            KeyState {
                key: key.to_owned(),
                lookups: group.len(),
                answered: answered.len(),
                precision: (weight > 0.0).then_some(correct / weight),
                answering: answers_it(latest),
                answered_weight: weight,
                effective_answered: if weight > 0.0 {
                    weight * weight / squares
                } else {
                    0.0
                },
            }
        })
        .collect();
    keys.sort_by(|a, b| b.lookups.cmp(&a.lookups).then_with(|| a.key.cmp(&b.key)));
    ThresholdReplay {
        keys: Some(keys),
        ..replay
    }
}

/// Precision as a non-decreasing function of the score: isotonic regression of whether each answer matched on its score,
/// by pooling adjacent violators. The blocks go from the lowest score up; a block's precision is above the one below it.
fn pool(matches: &[Answer]) -> Vec<Block> {
    // Answers of one score form a group, in replay order; groups go from the lowest score up.
    let mut sorted: Vec<&Answer> = matches.iter().collect();
    sorted.sort_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(Ordering::Equal));

    let mut blocks: Vec<Block> = Vec::new();
    for group in sorted.chunk_by(|a, b| a.score == b.score) {
        let mut block = Block {
            lowest: group[0].score,
            count: group.len(),
            weight: group.iter().fold(0.0, |sum, m| sum + m.weight),
            correct: group
                .iter()
                .filter(|m| m.correct)
                .fold(0.0, |sum, m| sum + m.weight),
            squares: group.iter().fold(0.0, |sum, m| sum + m.weight * m.weight),
        };
        while let Some(below) = blocks.last().copied()
            && below.precision() >= block.precision()
        {
            blocks.pop();
            block = Block {
                lowest: below.lowest,
                count: below.count + block.count,
                weight: below.weight + block.weight,
                correct: below.correct + block.correct,
                squares: below.squares + block.squares,
            };
        }

        blocks.push(block);
    }
    blocks
}

/// Fits precision as a non-decreasing function of the score ([`pool`]), then walks the fitted blocks from the highest score down while each block's own precision meets the target. The threshold
/// is the lowest score of the last such block; the most precise is the first block, from the top, whose answers above it
/// are worth `minimum_answered`.
fn fit(
    matches: &[Answer],
    lookups: usize,
    lookup_weight: f64,
    target_precision: f64,
    minimum_answered: usize,
) -> ThresholdReplay {
    let blocks = pool(matches);
    let mut chosen: Option<ThresholdChoice> = None;
    let mut most_precise: Option<ThresholdChoice> = None;
    let mut meets = true;
    let (mut count, mut weight, mut correct, mut squares) = (0_usize, 0.0_f64, 0.0_f64, 0.0_f64);
    for block in blocks.iter().rev() {
        if !meets && most_precise.is_some() {
            break;
        }

        count += block.count;
        weight += block.weight;
        correct += block.correct;
        squares += block.squares;
        meets &= block.precision() >= target_precision;
        let effective = weight * weight / squares;
        if effective >= minimum_answered as f64 {
            let threshold = ThresholdChoice {
                threshold: block.lowest,
                precision: correct / weight,
                answer_rate: weight / lookup_weight,
                answered: count,
                lookups,
                answered_weight: weight,
                effective_answered: effective,
                similarity_floor: None,
                promise: correct / weight,
                promise_answered: count as f64,
                optimism: 0.0,
            };
            if most_precise.is_none() {
                most_precise = Some(threshold.clone());
            }
            if meets {
                chosen = Some(threshold);
            }
        }
    }

    ThresholdReplay {
        chosen,
        absence: None,
        most_precise,
        lookups,
        candidates: matches.len(),
        reach: reach(matches),
        keys: None,
    }
    .explained()
}

/// What `matches` are worth together; `None` when there are none.
fn reach(matches: &[Answer]) -> Option<Reach> {
    if matches.is_empty() {
        return None;
    }
    let weight = matches.iter().fold(0.0, |sum, m| sum + m.weight);
    let squares = matches.iter().fold(0.0, |sum, m| sum + m.weight * m.weight);
    Some(Reach {
        answered_weight: weight,
        effective_answered: weight * weight / squares,
    })
}

/// The replays of an attribute's two memory layers, in the order a suggestion consults them.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LayerThresholds {
    /// For the key threshold, replayed on every lookup.
    pub key: ThresholdReplay,
    /// For the memory threshold, replayed on the lookups the chosen key threshold would not have answered.
    pub memory: ThresholdReplay,
    /// How much the batches the latest records were settled in flatter the promise; `None` when none of them names its
    /// batch ([`Record::batch`]).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub batches: Option<BatchCheck>,
}

/// What the batches among the latest [`RECENT_RECORDS`] records do to a promise. Records settled together — several at
/// once from one source, alike in what they show — can be right or wrong together, and the replay then counts more
/// independent answers than there are. The latest records are split in two [`BATCH_SPLITS`] times; on each split the
/// thresholds are chosen on one half, by the same rule, and the answers they give on the other half are counted, both
/// ways. Split by batch, no batch is on both sides; split by record, batch mates are. Where `across_records` is above
/// `across_batches` by more than chance, the batches flatter a promise taken on records they span, and `across_batches`
/// is the closer count of what the next batches will get. Both are counts of the choosing, not of the thresholds chosen
/// on all the records: on records whose batches are not right or wrong together, they can sit above the precision the
/// next records get by more than the promise does. A record that names no batch is a batch of its own.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BatchCheck {
    /// The share of the answers counted across halves of the batches that matched, weighted; `None` when no half chose
    /// thresholds that answered.
    pub across_batches: Option<f64>,
    /// How many answers `across_batches` counts, over every split and both ways.
    pub across_batches_answered: usize,
    /// The share of the answers counted across halves of the records that matched, weighted; `None` as for
    /// `across_batches`.
    pub across_records: Option<f64>,
    /// How many answers `across_records` counts.
    pub across_records_answered: usize,
    /// How many batches the latest records came in, a record that names none counting as one.
    pub batches: usize,
    /// How many answers a batch holding more than one holds, in the mean that weighs batch sizes as the correlation does
    /// (n₀ of a one-way analysis of variance); `None` when fewer than two batches hold more than one answer.
    pub batch_size: Option<f64>,
    /// How much the answers of one batch are right or wrong together, under the thresholds chosen on all the records:
    /// the intraclass correlation ICC(1) of whether an answer matched, over the batches holding more than one answer;
    /// `None` as for `batch_size`.
    pub correlation: Option<f64>,
    /// `1 + (batch_size − 1) × correlation` — how many answers count as one independent answer. Near one, batches flatter
    /// nothing; well above it (seven on public device event reports that flattered a promise by 1.6 points), they do.
    pub design_effect: Option<f64>,
}

/// How [`select_layers`] chooses and what it reports along the way.
#[derive(Default)]
pub struct LayerOptions<'a> {
    /// How the two thresholds are chosen.
    pub rule: ThresholdRule,
    /// Handed the decision record of every record the replay asks about, in settlement order: what the key layer and
    /// the similar record layer made of it whatever the thresholds, and what it was settled as. The thresholds are
    /// chosen from exactly these records.
    pub sink: Option<&'a mut dyn FnMut(&DecisionRecord)>,
    /// The [`ThresholdChoice::optimism`] of the key attributes' own choice, when [`select_key_fields`] picked them on
    /// these records: the key layer's promise is lowered by it when it is more than its own. 0 for attributes chosen by hand.
    pub key_optimism: f64,
}

/// What the similar record layer made of one lookup: the vote's score, whether its value matched, the similarity of
/// the nearest record voting for it, and whether more than one record voted.
#[derive(Clone, Copy, Debug)]
struct Vote {
    score: f64,
    correct: bool,
    nearest: f64,
    voted: bool,
}

/// One record of a layers replay: whether the key layer was asked and what its best value was, whether the similar
/// record layer was asked and how it voted, the record's weight and its place in settlement order.
#[derive(Clone, Debug)]
pub(crate) struct Step {
    key_looked: bool,
    key: Option<First>,
    looked: bool,
    vote: Option<Vote>,
    weight: f64,
    order: usize,
    /// The batch the record was settled in, when it names one.
    batch: Option<String>,
    /// For a coarse replay: the level as the keys and the vote back it, and whether the attribute's value layers answered.
    coarse: Option<CoarseStep>,
}

/// What an attribute's coarse level made of one lookup: the score of the class the keys back and whether it was the
/// settled value's, and how the similar records voted for a class. Whether the value layers answered first depends on
/// their thresholds, so it is read off the step when the level's thresholds are chosen ([`value_answered`]).
#[derive(Clone, Copy, Debug)]
struct CoarseStep {
    keys: Option<(f64, bool)>,
    vote: Option<Vote>,
}

/// The share of a threshold's answers whose nearest voter may fall below its similarity floor.
const FLOOR_SHARE: f64 = 0.01;

/// Why the layer selections refuse an attribute that takes several values, and where its key layer's threshold is
/// chosen instead.
fn several_values_refusal(attribute: &str) -> String {
    format!(
        "'{attribute}' takes several values; the similar record layer does not answer it — choose the key layer's \
         threshold with select_key_fields"
    )
}

/// Chooses `attribute`'s key threshold and memory threshold together by replaying `records` through both memories, which
/// must be empty and configured as the ones in use. Each record, in settlement order, is asked about before it is put
/// in: the key layer as [`select_key_threshold`] asks it, and the similar record layer with the evidence of the values
/// that had arrived before the attribute, voting among the attribute's `similar_votes` nearest records. The record
/// memory keeps one record per case — evidence that reads the same after normalization — the latest settled. The key
/// threshold is chosen on every lookup; the memory threshold on the lookups the chosen key threshold would not have
/// answered, and with more than one voter each memory choice carries its similarity floor.
///
/// By [`ThresholdRule::Pooled`] each layer's `chosen` is that layer's half of the pair, `None` when the pair leaves the
/// layer silent; its precision, answer rate and promise are the layer's own, over the whole replay, and the precision of
/// the two layers' answers together held the target on the lookups the pair was chosen on. `most_precise` is as under
/// [`ThresholdRule::EveryBand`]. The attribute's thresholds as they stand in `schema` (`key_threshold`,
/// `memory_threshold`, `memory_floor`) decide only how far back the rule reaches.
///
/// When any of the latest [`RECENT_RECORDS`] records names its batch, `batches` says what the batches do to the promise
/// ([`BatchCheck`]).
///
/// # Panics
/// When `target_precision` is outside (0, 1], `minimum_answered` is 0, the attribute is not decided, or it takes several
/// values — the similar record layer does not answer such an attribute.
pub fn select_layers(
    key_memory: &mut KeyMemory,
    memory: &mut LexicalMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
    options: LayerOptions,
) -> LayerThresholds {
    choice.check();
    let definition = schema.attribute(attribute);
    assert!(
        definition.role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    assert!(
        !definition.multiple,
        "{}",
        several_values_refusal(attribute)
    );

    let mut ignore = |_: &DecisionRecord| {};
    let (steps, latest) = replay(
        key_memory,
        memory,
        schema,
        attribute,
        records,
        choice.counted(),
        Replaying::Values(options.sink.unwrap_or(&mut ignore)),
    );
    let mut thresholds = layers(&steps, latest, definition, choice, options.rule);
    if let Some(key) = thresholds.key.chosen.take() {
        let optimism = key.optimism.max(options.key_optimism);
        thresholds.key.chosen = Some(key.less(optimism));
    }
    let batches = batch_check(
        &steps,
        latest,
        definition,
        choice,
        options.rule,
        &thresholds,
    );
    LayerThresholds {
        batches,
        ..thresholds
    }
}

/// The layer thresholds chosen on a layers replay's steps, `batches` left out.
pub(crate) fn layers(
    steps: &[Step],
    latest: usize,
    definition: &crate::schema::Attribute,
    choice: Choice,
    rule: ThresholdRule,
) -> LayerThresholds {
    let keyed: Vec<&Step> = steps.iter().filter(|s| s.key_looked).collect();
    let answers: Vec<Answer> = keyed
        .iter()
        .filter_map(|s| {
            s.key.as_ref().map(|first| Answer {
                score: first.score,
                correct: first.matches,
                weight: s.weight,
                order: s.order,
                key: Some(first.key.clone()),
                caught: first.caught,
                missed: false,
            })
        })
        .collect();
    let uncaught: Vec<Answer> = answers.iter().filter(|a| !a.caught).cloned().collect();
    let mut key_replay = fit_recent(
        &uncaught,
        keyed.len(),
        keyed.iter().fold(0.0, |sum, s| sum + s.weight),
        latest,
        choice.target_precision,
        choice.minimum_answered,
    );
    let mut pooled_memory = None;
    if rule == ThresholdRule::Pooled {
        let (key_threshold, similar_threshold) = pooled(
            steps,
            definition,
            choice.target_precision,
            choice.minimum_answered,
        );
        key_replay = ThresholdReplay {
            chosen: key_threshold.and_then(|k| {
                at(
                    &uncaught,
                    keyed.len(),
                    keyed.iter().fold(0.0, |sum, s| sum + s.weight),
                    latest,
                    k,
                    choice.minimum_answered,
                )
            }),
            ..key_replay
        }
        .explained();
        pooled_memory = Some(similar_threshold);
    }

    let key = with_keys(key_replay, &answers);

    let chosen = key.chosen.as_ref().map(|c| c.threshold);
    // Left to the similar record layer: what the chosen key threshold does not answer — but not a lookup under a key
    // that settled a value to catch, which no layer answers.
    let left: Vec<&Step> = steps
        .iter()
        .filter(|s| {
            s.looked
                && !s.key.as_ref().is_some_and(|first| first.caught)
                && !chosen.is_some_and(|t| {
                    s.key
                        .as_ref()
                        .is_some_and(|first| !first.caught && first.score >= t)
                })
        })
        .collect();
    let memory = similarity(
        &left,
        latest,
        definition.similar_votes,
        choice.target_precision,
        choice.minimum_answered,
        pooled_memory,
    );
    LayerThresholds {
        key,
        memory,
        batches: None,
    }
}

/// [`ThresholdRule::Pooled`]: of the attribute's latest lookups, reaching back for answers as the rule says, the key and
/// similar record thresholds that answer the most while the precision of their answers together holds the target at
/// [`POOLED_STANDARD_ERRORS`] standard errors, on at least the minimum number of answers. Key thresholds are tried from
/// none down through the key scores seen (at most [`POOLED_KEY_CANDIDATES`] of them, evenly spread), and for each, every
/// similarity score at which ties end; the first pair to answer the most wins. `None` for a layer the pair leaves
/// silent — both when no pair holds the target.
fn pooled(
    steps: &[Step],
    definition: &crate::schema::Attribute,
    target_precision: f64,
    minimum_answered: usize,
) -> (Option<f64>, Option<f64>) {
    let lookups: Vec<&Step> = steps.iter().filter(|s| s.key_looked || s.looked).collect();
    let mut start = lookups.len().saturating_sub(POOLED_RECENT_LOOKUPS);
    if start > 0 {
        // Reach back while the attribute's thresholds as they stand answer fewer than the answers to rest on.
        let mut answered = 0_usize;
        let mut reach = 0_usize;
        for i in (0..lookups.len()).rev() {
            if answered_as_it_stands(lookups[i], definition) {
                answered += 1;
            }

            if answered >= POOLED_RECENT_ANSWERS {
                reach = i;
                break;
            }
        }

        start = start.min(reach);
    }

    let window = &lookups[start..];
    let mut keys: Vec<f64> = window
        .iter()
        .filter(|s| s.key_looked)
        .filter_map(|s| s.key.as_ref().filter(|k| !k.caught).map(|k| k.score))
        .collect();
    keys.sort_by(f64::total_cmp);
    keys.dedup();
    let mut similar: Vec<(&Step, Vote)> = window
        .iter()
        .filter(|s| s.looked && !s.key.as_ref().is_some_and(|k| k.caught))
        .filter_map(|s| s.vote.map(|v| (*s, v)))
        .collect();
    similar.sort_by(|a, b| b.1.score.total_cmp(&a.1.score));

    let mut best: Option<(usize, f64, f64)> = None;
    for key_threshold in key_candidates(&keys) {
        let key_answers = |s: &Step| {
            s.key_looked
                && s.key
                    .as_ref()
                    .is_some_and(|k| !k.caught && k.score >= key_threshold)
        };
        let (mut count, mut weight, mut correct, mut squares) =
            (0_usize, 0.0_f64, 0.0_f64, 0.0_f64);
        for s in window.iter().filter(|s| key_answers(s)) {
            count += 1;
            weight += s.weight;
            correct += if s.key.as_ref().is_some_and(|k| k.matches) {
                s.weight
            } else {
                0.0
            };
            squares += s.weight * s.weight;
        }

        let key_count = count;
        let mut most: i64 = if holds(weight, correct, squares, target_precision, minimum_answered) {
            count as i64
        } else {
            -1
        };
        let mut at_score = f64::INFINITY;
        for (i, (s, v)) in similar.iter().enumerate() {
            if !key_answers(s) {
                count += 1;
                weight += s.weight;
                correct += if v.correct { s.weight } else { 0.0 };
                squares += s.weight * s.weight;
            }

            let tie_ends = i == similar.len() - 1 || similar[i + 1].1.score != v.score;
            if tie_ends
                && count > key_count
                && count as i64 > most
                && holds(weight, correct, squares, target_precision, minimum_answered)
            {
                most = count as i64;
                at_score = v.score;
            }
        }

        if most > 0 && best.is_none_or(|(c, _, _)| most as usize > c) {
            best = Some((most as usize, key_threshold, at_score));
        }
    }

    match best {
        Some((_, k, s)) => (
            (!k.is_infinite()).then_some(k),
            (!s.is_infinite()).then_some(s),
        ),
        None => (None, None),
    }
}

/// None, then the key scores seen from the highest down — or, when there are more than [`POOLED_KEY_CANDIDATES`], that
/// many evenly spread between the lowest and the highest, interpolated linearly between neighbouring scores.
fn key_candidates(ascending: &[f64]) -> Vec<f64> {
    let mut spread: Vec<f64> = if ascending.len() > POOLED_KEY_CANDIDATES {
        let last = ascending.len() - 1;
        (0..POOLED_KEY_CANDIDATES)
            .map(|i| {
                let position = (i as f64 * last as f64) / (POOLED_KEY_CANDIDATES - 1) as f64;
                let below = position.floor() as usize;
                if below >= last {
                    ascending[last]
                } else {
                    ascending[below]
                        + ((position - below as f64) * (ascending[below + 1] - ascending[below]))
                }
            })
            .collect()
    } else {
        ascending.to_vec()
    };
    spread.sort_by(|a, b| b.total_cmp(a));
    spread.dedup();
    let mut candidates = vec![f64::INFINITY];
    candidates.extend(spread);
    candidates
}

/// Whether answers of this weight hold the target at the low end of their Wilson interval at
/// [`POOLED_STANDARD_ERRORS`], resting on at least the minimum number.
fn holds(
    weight: f64,
    correct: f64,
    squares: f64,
    target_precision: f64,
    minimum_answered: usize,
) -> bool {
    if weight <= 0.0 {
        return false;
    }

    let effective = weight * weight / squares;
    effective >= minimum_answered as f64
        && lower_at(correct / weight, effective, POOLED_STANDARD_ERRORS) >= target_precision
}

/// Whether the attribute's thresholds as they stand would have answered the lookup, as a suggestion does.
fn answered_as_it_stands(step: &Step, definition: &crate::schema::Attribute) -> bool {
    answer(
        step,
        definition.key_threshold,
        definition.memory_threshold,
        definition.memory_floor,
    )
    .is_some()
}

/// Whether the lookup's answer at these thresholds matched, as a suggestion would have answered it; `None` when it
/// would not have been answered — a lookup under a key that settled a value to catch never is.
fn answer(
    step: &Step,
    key_threshold: Option<f64>,
    memory_threshold: Option<f64>,
    memory_floor: Option<f64>,
) -> Option<bool> {
    if step.key.as_ref().is_some_and(|k| k.caught) {
        return None;
    }

    if let (true, Some(k), Some(t)) = (step.key_looked, step.key.as_ref(), key_threshold)
        && k.score >= t
    {
        return Some(k.matches);
    }

    match (step.vote, memory_threshold) {
        (Some(v), Some(t))
            if step.looked
                && v.score >= t
                && !(v.voted && memory_floor.is_some_and(|floor| v.nearest < floor)) =>
        {
            Some(v.correct)
        }
        _ => None,
    }
}

/// The thresholds a layers choice answers with: the key threshold, the memory threshold and its floor.
fn answering(thresholds: &LayerThresholds) -> (Option<f64>, Option<f64>, Option<f64>) {
    let memory = thresholds.memory.chosen.as_ref();
    (
        thresholds.key.chosen.as_ref().map(|c| c.threshold),
        memory.map(|c| c.threshold),
        memory.and_then(|c| c.similarity_floor),
    )
}

/// [`BatchCheck`] over the steps of the latest [`RECENT_RECORDS`] records; `None` when none of them names its batch.
pub(crate) fn batch_check(
    steps: &[Step],
    latest: usize,
    definition: &crate::schema::Attribute,
    choice: Choice,
    rule: ThresholdRule,
    thresholds: &LayerThresholds,
) -> Option<BatchCheck> {
    let recent: Vec<&Step> = steps
        .iter()
        .filter(|s| s.order as i64 > latest as i64 - RECENT_RECORDS as i64)
        .collect();
    if !recent.iter().any(|s| s.batch.is_some()) {
        return None;
    }

    // Each step's batch as a number, in the order the batches first come; a step that names none is one of its own.
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    let mut batch_of = Vec::with_capacity(recent.len());
    let mut batches = 0_usize;
    for step in &recent {
        let number = match step.batch.as_deref() {
            Some(name) => *numbers.entry(name).or_insert_with(|| {
                batches += 1;
                batches - 1
            }),
            None => {
                batches += 1;
                batches - 1
            }
        };
        batch_of.push(number);
    }

    let mut random = SplitMix64(BATCH_SEED);
    let mut across_batches = Tally::default();
    let mut across_records = Tally::default();
    for _ in 0..BATCH_SPLITS {
        let by_batch: Vec<bool> = (0..batches).map(|_| random.coin()).collect();
        let halves: Vec<bool> = batch_of.iter().map(|&b| by_batch[b]).collect();
        across_batches.cross(&recent, &halves, latest, definition, choice, rule);
        let halves: Vec<bool> = recent.iter().map(|_| random.coin()).collect();
        across_records.cross(&recent, &halves, latest, definition, choice, rule);
    }

    // Whether each answer under the thresholds chosen on all the records matched, by batch.
    let (key, similar, floor) = answering(thresholds);
    let mut by_batch: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    for (step, &batch) in recent.iter().zip(&batch_of) {
        if let Some(correct) = answer(step, key, similar, floor) {
            let (count, right) = by_batch.entry(batch).or_insert((0, 0));
            *count += 1;
            *right += usize::from(correct);
        }
    }
    let (batch_size, correlation) = intraclass(by_batch.values().copied().filter(|(n, _)| *n >= 2));

    Some(BatchCheck {
        across_batches: across_batches.precision(),
        across_batches_answered: across_batches.answered,
        across_records: across_records.precision(),
        across_records_answered: across_records.answered,
        batches,
        batch_size,
        correlation,
        design_effect: batch_size
            .zip(correlation)
            .map(|(n, icc)| 1.0 + ((n - 1.0) * icc)),
    })
}

/// Answers counted across halves: how many, their weight and the weight of those that matched.
#[derive(Default)]
struct Tally {
    answered: usize,
    weight: f64,
    correct: f64,
}

impl Tally {
    /// Chooses on each half of `steps` (`halves` says which) and counts the other half's answers at its thresholds.
    fn cross(
        &mut self,
        steps: &[&Step],
        halves: &[bool],
        latest: usize,
        definition: &crate::schema::Attribute,
        choice: Choice,
        rule: ThresholdRule,
    ) {
        for side in [false, true] {
            let fitted: Vec<Step> = steps
                .iter()
                .zip(halves)
                .filter(|(_, h)| **h == side)
                .map(|(s, _)| (*s).clone())
                .collect();
            let (key, similar, floor) =
                answering(&layers(&fitted, latest, definition, choice, rule));
            for (step, _) in steps.iter().zip(halves).filter(|(_, h)| **h != side) {
                if let Some(correct) = answer(step, key, similar, floor) {
                    self.answered += 1;
                    self.weight += step.weight;
                    self.correct += if correct { step.weight } else { 0.0 };
                }
            }
        }
    }

    fn precision(&self) -> Option<f64> {
        (self.weight > 0.0).then_some(self.correct / self.weight)
    }
}

/// The n₀-adjusted mean size and the ICC(1) of a one-way analysis of variance over groups given as (answers, matched);
/// both `None` with fewer than two groups or no answer beyond one per group.
fn intraclass(groups: impl Iterator<Item = (usize, usize)>) -> (Option<f64>, Option<f64>) {
    let groups: Vec<(usize, usize)> = groups.collect();
    let k = groups.len();
    let n: usize = groups.iter().map(|(count, _)| count).sum();
    if k < 2 || n <= k {
        return (None, None);
    }

    let right: usize = groups.iter().map(|(_, right)| right).sum();
    let grand = right as f64 / n as f64;
    let (mut between, mut within, mut squares) = (0.0_f64, 0.0_f64, 0.0_f64);
    for &(count, right) in &groups {
        let (count, right) = (count as f64, right as f64);
        let mean = right / count;
        between += count * (mean - grand) * (mean - grand);
        // Of 0/1 values: Σ (y − mean)² = right − count · mean².
        within += right - (count * mean * mean);
        squares += count * count;
    }

    let msb = between / (k - 1) as f64;
    let msw = within / (n - k) as f64;
    let n0 = (n as f64 - (squares / n as f64)) / (k - 1) as f64;
    let denominator = msb + ((n0 - 1.0) * msw);
    let icc = (denominator > 0.0).then_some((msb - msw) / denominator);
    (Some(n0), icc)
}

/// SplitMix64 — a small generator with a fixed seed, so a split comes out the same on every platform.
struct SplitMix64(u64);

impl SplitMix64 {
    fn coin(&mut self) -> bool {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) & 1 == 1
    }
}

/// Chooses the thresholds of `attribute`'s coarse level in the order a suggestion offers it: on the lookups the attribute's
/// value layers leave unanswered at the thresholds it has (its key threshold, its memory threshold with its floor —
/// choose those first), the class the keys back, as [`select_key_threshold`] chooses for a value; on the lookups that
/// leaves, the class the similar records vote for, as [`select_layers`] chooses the memory threshold, with its
/// similarity floor. A class is right when it is the settled value's ([`CoarseLevel::of`]). Each record is asked
/// about in memories holding only the records settled before it, then put into both, as for the value. Each replay's
/// lookups count only the lookups left to it.
///
/// [`CoarseLevel::of`]: crate::schema::CoarseLevel::of
///
/// # Panics
/// As [`select_layers`], and when the attribute has no coarse level.
pub fn select_coarse(
    key_memory: &mut KeyMemory,
    memory: &mut LexicalMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
) -> LayerThresholds {
    select_coarse_with(
        key_memory,
        memory,
        schema,
        attribute,
        records,
        choice,
        &mut |_| {},
    )
}

/// As [`select_coarse`], handing `sink` the decision record of every record the replay asks about, in settlement
/// order — with what the coarse level made of it ([`DecisionRecord::coarse`]).
///
/// # Panics
/// As [`select_coarse`].
pub fn select_coarse_with(
    key_memory: &mut KeyMemory,
    memory: &mut LexicalMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
    sink: &mut dyn FnMut(&DecisionRecord),
) -> LayerThresholds {
    choice.check();
    let definition = schema.attribute(attribute);
    assert!(
        definition.role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    assert!(
        !definition.multiple,
        "{}",
        several_values_refusal(attribute)
    );
    assert!(
        definition.coarse.is_some(),
        "'{attribute}' has no coarse level to choose thresholds for"
    );

    let (steps, latest) = replay(
        key_memory,
        memory,
        schema,
        attribute,
        records,
        choice.counted(),
        Replaying::Coarse(sink),
    );
    coarse_layers(&steps, latest, definition, choice)
}

/// Whether `definition`'s value layers answered a lookup at its thresholds — the key layer with a strong enough key that
/// settled no value to catch, or the similar record layer with a strong enough vote whose nearest voter, when several
/// voted, clears the floor. Only where they do not is the coarse level offered.
fn value_answered(key: Option<&First>, vote: Option<Vote>, definition: &Attribute) -> bool {
    let caught = key.is_some_and(|first| first.caught);
    key.is_some_and(|f| !f.caught && definition.key_threshold.is_some_and(|t| f.score >= t))
        || !caught
            && vote.is_some_and(|v| {
                definition.memory_threshold.is_some_and(|t| v.score >= t)
                    && !(v.voted
                        && definition
                            .memory_floor
                            .is_some_and(|floor| v.nearest < floor))
            })
}

/// Chooses the coarse level's thresholds from a coarse replay's steps, on the lookups `definition`'s value layers leave
/// at the thresholds it has — what [`select_coarse`] does once it has replayed.
pub(crate) fn coarse_layers(
    steps: &[Step],
    latest: usize,
    definition: &Attribute,
    choice: Choice,
) -> LayerThresholds {
    // What the level made of each lookup the value layers left, as a step whose vote is the class's — not one under a
    // key that settled a value to catch, where the level is not offered either.
    let left: Vec<(Step, Option<(f64, bool)>)> = steps
        .iter()
        .filter_map(|s| {
            let coarse = s.coarse.expect("a coarse replay's step");
            let caught = s.key.as_ref().is_some_and(|first| first.caught);
            let answered = value_answered(s.key.as_ref(), s.vote, definition);
            ((s.key_looked || s.looked) && !answered && !caught).then(|| {
                let step = Step {
                    vote: coarse.vote,
                    ..s.clone()
                };
                (step, coarse.keys)
            })
        })
        .collect();
    let answers: Vec<Answer> = left
        .iter()
        .filter_map(|(s, keys)| {
            keys.map(|(score, correct)| Answer {
                score,
                correct,
                weight: s.weight,
                order: s.order,
                key: None,
                caught: false,
                missed: false,
            })
        })
        .collect();
    let key = fit_recent(
        &answers,
        left.len(),
        left.iter().fold(0.0, |sum, (s, _)| sum + s.weight),
        latest,
        choice.target_precision,
        choice.minimum_answered,
    );

    let chosen = key.chosen.as_ref().map(|c| c.threshold);
    let rest: Vec<&Step> = left
        .iter()
        .filter(|(_, keys)| !chosen.is_some_and(|t| keys.is_some_and(|(score, _)| score >= t)))
        .map(|(s, _)| s)
        .collect();
    let memory = similarity(
        &rest,
        latest,
        definition.similar_votes,
        choice.target_precision,
        choice.minimum_answered,
        None,
    );
    LayerThresholds {
        key,
        memory,
        batches: None,
    }
}

/// The records as memory remembers them ([`Record::remembered`]) in settlement order — by settlement time, then id; records
/// settled at the same time and under the same id keep the order they came in. A record nothing was filled in is borrowed,
/// not copied: a replay holds one reference a record instead of a second copy of all of them.
fn in_settlement_order(records: &[Record]) -> Vec<Cow<'_, Record>> {
    let mut ordered: Vec<&Record> = records.iter().collect();
    ordered.sort_by(|a, b| {
        a.settled_at
            .cmp(&b.settled_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    ordered.into_iter().map(Record::as_remembered).collect()
}

/// What a replay is for: the value layers or the coarse level as well, handing each lookup's decision record to a sink.
pub(crate) enum Replaying<'s> {
    Values(&'s mut dyn FnMut(&DecisionRecord)),
    Coarse(&'s mut dyn FnMut(&DecisionRecord)),
}

/// Replays the records in settlement order, asking each memory about each record before putting it in — the
/// record memory keeping one record per case.
fn replay(
    key_memory: &mut KeyMemory,
    memory: &mut LexicalMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    counting: Counted,
    replaying: Replaying,
) -> (Vec<Step>, usize) {
    let mut state = ReplayState::default();
    carry_on(
        &mut state, key_memory, memory, schema, attribute, records, counting, replaying,
    );
    (state.steps, state.order)
}

/// Where a replay stands: its steps, the records the record memory holds and the case each represents, how many
/// records it has gone through, and the last of them in settlement order.
#[derive(Default, Clone)]
pub(crate) struct ReplayState {
    pub(crate) steps: Vec<Step>,
    remembered: usize,
    cases: HashMap<String, String>,
    case_of: HashMap<String, String>,
    pub(crate) order: usize,
    pub(crate) last: Option<(i64, String)>,
}

/// Carries a replay on through `records`, all settled after those it has gone through, with the memories it left —
/// the same steps, and the same memories, as replaying them all from the start.
#[allow(clippy::too_many_arguments)]
pub(crate) fn carry_on(
    state: &mut ReplayState,
    key_memory: &mut KeyMemory,
    memory: &mut LexicalMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    counting: Counted,
    replaying: Replaying,
) {
    let (coarse, sink) = match replaying {
        Replaying::Values(sink) => (false, sink),
        Replaying::Coarse(sink) => (true, sink),
    };
    let task = format!("{}/{attribute}", schema.name());
    let definition = schema.attribute(attribute);
    let votes = definition.similar_votes;
    let ordered = in_settlement_order(records);

    if let (Some(last), Some(first)) = (&state.last, ordered.first()) {
        assert!(
            (first.settled_at, first.id.as_str()) > (last.0, last.1.as_str()),
            "records carried on with must be settled after those replayed"
        );
    }
    let mut steps = std::mem::take(&mut state.steps);
    let mut remembered = state.remembered;
    let mut cases = std::mem::take(&mut state.cases); // case → the record representing it
    let mut case_of = std::mem::take(&mut state.case_of); // record → the case it represents
    let mut order = state.order;
    for record in &ordered {
        order += 1;
        let Some(settled) = record.values.get(attribute) else {
            continue;
        };

        // A record settled again is not its own evidence.
        key_memory.remove(schema.name(), &record.id);
        if let Some(own) = case_of.remove(&record.id) {
            memory.forget(&task, &record.id);
            cases.remove(&own);
            remembered -= 1;
        }

        // Asked with what the attribute's last suggestion saw; remembered, below, with everything.
        let before = arrived(schema, record, attribute, &record.values);
        let before_sets = arrived(schema, record, attribute, &record.sets);
        let key_looked = key_memory.count(schema.name()) > 0;
        let asked = Lookup::new(schema, attribute, &before).sets(&before_sets);
        let first = if key_looked {
            key_memory.first(&asked, settled)
        } else {
            None
        };
        let evidence = schema.evidence(attribute, &record.values, &record.sets);
        // As a suggestion does: only records whose value lies in the attribute's domain vote.
        let found: Vec<_> = if remembered > 0 {
            memory
                .nearest(
                    &task,
                    &schema.evidence(attribute, &before, &before_sets),
                    votes,
                )
                .into_iter()
                .filter(|m| definition.admits_in(&m.answer, &before, &before_sets))
                .collect()
        } else {
            Vec::new()
        };
        let decided = similar_vote::decide(&found, votes);
        let vote = decided.as_ref().map(|(winner, score)| Vote {
            score: *score,
            correct: winner.answer == *settled,
            nearest: winner.similarity,
            voted: similar_vote::voters(&found, votes) > 1,
        });
        let (coarse_step, coarse_look) = match &definition.coarse {
            Some(level) if coarse => {
                // As a suggestion: the value layers answer at the attribute's own thresholds; only where they do not is
                // the level offered.
                let value_answered = value_answered(first.as_ref(), vote, definition);
                let class = level.of(settled);
                let keys = if key_looked {
                    coarse_groups::keys(&key_memory.keyed_values(&asked), level)
                } else {
                    None
                };
                let voted_class = coarse_groups::vote(&found, votes, level);
                let step = CoarseStep {
                    keys: keys.as_ref().map(|(c, score, _)| (*score, *c == class)),
                    vote: voted_class.as_ref().map(|(c, score, nearest, voted)| Vote {
                        score: *score,
                        correct: *c == class,
                        nearest: nearest.similarity,
                        voted: *voted,
                    }),
                };
                let look = CoarseLook {
                    value_answered,
                    keys: keys.map(|(c, strength, key)| KeyLook {
                        strength,
                        correct: Some(c == class),
                        value: c,
                        key: key.to_string(),
                        caught: false,
                    }),
                    vote: voted_class.map(|(c, score, nearest, voted)| SimilarLook {
                        score,
                        correct: Some(c == class),
                        value: c,
                        record: nearest.source,
                        nearest: nearest.similarity,
                        voted,
                    }),
                };
                (Some(step), Some(look))
            }
            _ => (None, None),
        };

        // A settlement not counted is replayed into memory like any other, but not asked about.
        let weight = weight(record, attribute, counting);
        let counted = weight > 0.0;
        sink(&DecisionRecord {
            record: record.id.clone(),
            attribute: attribute.to_owned(),
            order: Some(order as u64),
            weight,
            key: first.as_ref().map(|f| KeyLook {
                strength: f.score,
                value: f.value.clone(),
                correct: Some(f.matches),
                key: f.key.clone(),
                caught: f.caught,
            }),
            similar: decided
                .as_ref()
                .zip(vote)
                .map(|((winner, _), v)| SimilarLook {
                    score: v.score,
                    value: winner.answer.clone(),
                    record: winner.source.clone(),
                    correct: Some(v.correct),
                    nearest: v.nearest,
                    voted: v.voted,
                }),
            coarse: coarse_look,
            typed: None,
            answered: None,
            settled: Some(settled.clone()),
            settlement: record.settlements.get(attribute).copied(),
            probability: record.probabilities.get(attribute).copied(),
        });
        steps.push(Step {
            key_looked: key_looked && counted,
            key: first,
            looked: remembered > 0 && counted,
            vote,
            weight,
            order,
            batch: record.batch.clone(),
            coarse: coarse_step,
        });
        key_memory.put_for(schema, record, attribute);

        let case = text::normalize(&evidence);
        if let Some(earlier) = cases.get(&case) {
            memory.forget(&task, earlier);
            case_of.remove(earlier);
            remembered -= 1;
        }

        cases.insert(case.clone(), record.id.clone());
        case_of.insert(record.id.clone(), case);
        memory.remember(&task, &record.id, &evidence, settled);
        remembered += 1;
    }

    if let Some(last) = ordered.last() {
        state.last = Some((last.settled_at, last.id.clone()));
    }
    (
        state.steps,
        state.remembered,
        state.cases,
        state.case_of,
        state.order,
    ) = (steps, remembered, cases, case_of, order);
}

/// The similarity choice over the given lookups: every one counts, answered or not. With more than one voter each
/// threshold carries the similarity floor of the answers it rests on.
fn similarity(
    looked: &[&Step],
    latest: usize,
    votes: usize,
    target_precision: f64,
    minimum_answered: usize,
    pooled: Option<Option<f64>>,
) -> ThresholdReplay {
    let voting: Vec<(&Step, Vote)> = looked
        .iter()
        .filter_map(|s| s.vote.map(|v| (*s, v)))
        .collect();
    let answers: Vec<Answer> = voting
        .iter()
        .map(|(s, v)| Answer {
            score: v.score,
            correct: v.correct,
            weight: s.weight,
            order: s.order,
            key: None,
            caught: false,
            missed: false,
        })
        .collect();
    let mut replay = fit_recent(
        &answers,
        looked.len(),
        looked.iter().fold(0.0, |sum, s| sum + s.weight),
        latest,
        target_precision,
        minimum_answered,
    );
    if let Some(threshold) = pooled {
        replay = ThresholdReplay {
            chosen: threshold.and_then(|t| {
                at(
                    &answers,
                    looked.len(),
                    looked.iter().fold(0.0, |sum, s| sum + s.weight),
                    latest,
                    t,
                    minimum_answered,
                )
            }),
            ..replay
        }
        .explained();
    }

    if votes == 1 {
        return replay;
    }

    // Only answers decided by a vote say how alike its voters were; a lone voter's score is its similarity already.
    let voted: Vec<(f64, f64)> = voting
        .iter()
        .filter(|(_, v)| v.voted)
        .map(|(_, v)| (v.score, v.nearest))
        .collect();
    let floored = |choice: Option<ThresholdChoice>| {
        choice.map(|c| ThresholdChoice {
            similarity_floor: similarity_floor(&voted, c.threshold),
            ..c
        })
    };
    ThresholdReplay {
        chosen: floored(replay.chosen),
        most_precise: floored(replay.most_precise),
        ..replay
    }
}

/// Of the answers decided by a vote at or above `threshold`, the nearest voter's similarity that only [`FLOOR_SHARE`]
/// of them fall below; `None` when there are none.
fn similarity_floor(answers: &[(f64, f64)], threshold: f64) -> Option<f64> {
    let mut nearest: Vec<f64> = answers
        .iter()
        .filter(|(score, _)| *score >= threshold)
        .map(|(_, nearest)| *nearest)
        .collect();
    if nearest.is_empty() {
        return None;
    }

    nearest.sort_by(f64::total_cmp);
    Some(nearest[(FLOOR_SHARE * (nearest.len() - 1) as f64) as usize])
}

/// One set of attributes tried for a decided attribute's key attributes, and how its key layer replayed.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyFieldsTrial {
    /// The attributes that keyed the decided attribute in this replay; empty for every attribute it rests on.
    pub key_fields: Vec<String>,
    /// The key layer's replay with them, as [`select_key_threshold`] makes it.
    pub replay: ThresholdReplay,
    /// When typing was counted, the typed thresholds with these attributes and their key threshold, as
    /// [`select_typed_key_thresholds`] makes them.
    pub typed: Option<TypedKeyThresholds>,
    /// What these attributes do to the values not to miss; `None` when the attribute names none
    /// ([`crate::schema::Attribute::must_catch`]).
    #[cfg_attr(feature = "serde", serde(default))]
    pub catching: Option<Catching>,
}

/// What a set of key attributes does to the values an attribute must not miss ([`crate::schema::Attribute::must_catch`]). Such
/// a value holds back every later record under a key it was settled under, so with fewer key attributes fewer records are held
/// back. Counted in decisions, as [`ThresholdChoice::answered_weight`] is, at each set's own chosen threshold, before
/// anything is typed.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Catching {
    /// The answers given where one of those values was settled and the answer is none of them.
    pub missed: f64,
    /// The same with every attribute the attribute rests on as its keys.
    pub missed_by_all_fields: f64,
    /// The answers given to records that would have been held back with every such attribute as a key.
    pub released: f64,
}

/// The attributes that should key a decided attribute in the settled key memory, chosen by replaying its key layer, and the
/// replays the choice was made from.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct KeyFieldsChoice {
    /// The attributes to name, in the order they were added; `None` when no narrower set gained more than every attribute the
    /// attribute rests on — leave the key attributes unset.
    pub key_fields: Option<Vec<String>>,
    /// The key layer's replay with the choice.
    pub chosen: ThresholdReplay,
    /// The key layer's replay keyed by every attribute the attribute rests on.
    pub all_fields: ThresholdReplay,
    /// Every set tried: each attribute it rests on alone, in the schema's order, then each set the greedy additions tried.
    pub trials: Vec<KeyFieldsTrial>,
    /// When typing was counted, the typed thresholds that go with the choice.
    pub typed: Option<TypedKeyThresholds>,
    /// What the choice does to the values not to miss; `None` when the attribute names none.
    #[cfg_attr(feature = "serde", serde(default))]
    pub catching: Option<Catching>,
}

/// The schema with `attribute` keyed by `key_fields` (every attribute it rests on when `None`) — attributes that support
/// it, so the schema stays valid.
fn keyed_by(schema: &Schema, attribute: &str, key_fields: Option<Vec<String>>) -> Schema {
    schema.derived(attribute, |f| f.key_fields = key_fields)
}

/// Chooses the attributes that should key `attribute` by the gain their chosen key threshold gives over the target precision —
/// the precision above the target times the answers' weight. Replays the key layer as [`select_key_threshold`] does with
/// each attribute the attribute rests on alone, ranks them by gain (a tie keeps the schema's order), then adds them in that order
/// while each addition gains more. The result names that set only if it gains more than every such attribute together.
/// A fresh default key memory serves each replay. With `typed_longest` above 0, each set is counted by its answers
/// before typing and while typing up to that many characters together ([`select_typed_key_thresholds`], with the set's
/// key threshold), and the typed thresholds for the choice come with it.
///
/// Where the attribute names values it must not miss, a set that misses more of them in the replay than every such attribute
/// together is never the choice, whatever it gains; among sets that miss too many, the one that misses fewer ranks first.
/// Records the narrower keys no longer hold back are answered all the same when that misses nothing more —
/// [`KeyFieldsChoice::catching`] says how many.
///
/// The promise of `chosen` allows for the attributes having been picked on the same records too
/// ([`ThresholdChoice::optimism`]). [`select_layers`], run next with the choice in the schema, sees only its own
/// thresholds being picked: hand it that figure ([`LayerOptions::key_optimism`]) and it promises no more than this did.
///
/// # Panics
/// As [`select_key_threshold`], and when typing is counted for an attribute that takes several values.
pub fn select_key_fields(
    schema: &Schema,
    attribute: &str,
    records: &[Record],
    choice: Choice,
    typed_longest: usize,
) -> KeyFieldsChoice {
    assert!(
        typed_longest == 0 || !schema.attribute(attribute).multiple,
        "'{attribute}' takes several values; typing is not counted for it"
    );
    // Each set tried with the answers it was chosen on.
    struct Tried {
        trial: KeyFieldsTrial,
        answers: KeyAnswers,
    }
    let catches = schema
        .attribute(attribute)
        .must_catch
        .as_ref()
        .is_some_and(|m| !m.is_empty());
    let replay = |key_fields: Option<Vec<String>>| {
        let resting = keyed_by(schema, attribute, key_fields.clone());
        let answers = key_answers(
            &mut KeyMemory::default(),
            &resting,
            attribute,
            records,
            choice,
        );
        let replay = answers.fit(choice);
        let typed = (typed_longest > 0).then(|| {
            // Any key threshold keeps the schema valid.
            let resting = resting.derived(attribute, |f| {
                f.key_threshold = replay.chosen.as_ref().map(|c| c.threshold);
            });
            select_typed_key_thresholds(
                &mut KeyMemory::default(),
                &resting,
                attribute,
                records,
                choice,
                typed_longest,
            )
        });
        Tried {
            trial: KeyFieldsTrial {
                replay,
                key_fields: key_fields.unwrap_or_default(),
                typed,
                catching: None,
            },
            answers,
        }
    };
    // Weighted: with checks, the decisions they stand for.
    let gain = |chosen: Option<&ThresholdChoice>| {
        chosen.map_or(0.0, |c| {
            (c.precision - choice.target_precision) * c.answered_weight
        })
    };
    let gains = |tried: &Tried| {
        gain(tried.trial.replay.chosen.as_ref())
            + tried.trial.typed.as_ref().map_or(0.0, |t| {
                t.by_length
                    .iter()
                    .fold(0.0, |sum, r| sum + gain(r.chosen.as_ref()))
            })
    };

    let all = replay(None);
    // Without a value to catch nothing is missed or held back, and the gain alone decides.
    let held: HashSet<usize> = all
        .answers
        .answers
        .iter()
        .filter(|a| a.caught)
        .map(|a| a.order)
        .collect();
    let given = |tried: &Tried, counts: &dyn Fn(&Answer) -> bool| {
        let Some(threshold) = tried.trial.replay.chosen.as_ref().map(|c| c.threshold) else {
            return 0.0;
        };
        tried
            .answers
            .answers
            .iter()
            .filter(|a| !a.caught && a.score >= threshold && counts(a))
            .fold(0.0, |sum, a| sum + a.weight)
    };
    let missed_by_all_fields = given(&all, &|a| a.missed);
    let catching = |tried: &Tried| {
        catches.then(|| Catching {
            missed: given(tried, &|a| a.missed),
            missed_by_all_fields,
            released: given(tried, &|a| held.contains(&a.order)),
        })
    };
    let replay = |key_fields: Vec<String>| {
        let mut tried = replay(Some(key_fields));
        tried.trial.catching = catching(&tried);
        tried
    };
    let excess = |tried: &Tried| {
        tried
            .trial
            .catching
            .map_or(0.0, |c| (c.missed - c.missed_by_all_fields).max(0.0))
    };
    // Best first: a set that gains anything, then the one that misses the least too much, then the most gain.
    let better = |a: &Tried, b: &Tried| {
        (gains(b) > 0.0)
            .cmp(&(gains(a) > 0.0))
            .then_with(|| excess(a).total_cmp(&excess(b)))
            .then_with(|| gains(b).partial_cmp(&gains(a)).unwrap_or(Ordering::Equal))
    };

    let evidence: Vec<String> = schema
        .attributes()
        .iter()
        .filter(|f| schema.supports(&f.name, attribute))
        .map(|f| f.name.clone())
        .collect();
    let mut tried: Vec<Tried> = evidence
        .iter()
        .map(|name| replay(vec![name.clone()]))
        .collect();
    let mut ranked: Vec<usize> = (0..tried.len()).collect();
    ranked.sort_by(|&a, &b| better(&tried[a], &tried[b]));

    let mut best = ranked.first().copied().filter(|&i| gains(&tried[i]) != 0.0);
    if let Some(best) = best.as_mut() {
        for &next in &ranked[1..] {
            let mut attributes = tried[*best].trial.key_fields.clone();
            if attributes.len() + 1 == evidence.len() {
                break; // every attribute it rests on: the replay without key attributes
            }

            attributes.push(tried[next].trial.key_fields[0].clone());
            tried.push(replay(attributes));
            let last = tried.len() - 1;
            if better(&tried[last], &tried[*best]) != Ordering::Less {
                break;
            }

            *best = last;
        }
    }
    let best = best.filter(|&i| excess(&tried[i]) == 0.0 && gains(&tried[i]) > gains(&all));

    let picked = best.map_or(&all, |i| &tried[i]);
    let mut chosen = picked.trial.replay.clone();
    if let Some(own) = chosen.chosen.take() {
        // The same pick made earlier in the history, among the sets tried: what its promises were too high by.
        let sets: Vec<Vec<Answer>> = std::iter::once(&all)
            .chain(&tried)
            .map(|t| {
                let uncaught = t.answers.answers.iter().filter(|a| !a.caught);
                uncaught.cloned().collect()
            })
            .collect();
        let (asked, latest) = (&all.answers.asked, all.answers.latest);
        let picking = optimism(asked, latest, choice.minimum_answered, |at| {
            let mut best: Option<(&[Answer], ThresholdChoice)> = None;
            for answers in &sets {
                let before = &answers[..answers.partition_point(|a| a.order <= at)];
                let chosen = fit(
                    before,
                    0,
                    1.0,
                    choice.target_precision,
                    choice.minimum_answered,
                )
                .chosen;
                if gain(chosen.as_ref()) > gain(best.as_ref().map(|(_, c)| c)) || best.is_none() {
                    let chosen = promised(chosen, before, at, choice.minimum_answered);
                    best = chosen.map(|c| (answers.as_slice(), c)).or(best);
                }
            }
            best
        });
        let optimism = own.optimism.max(picking);
        chosen.chosen = Some(own.less(optimism));
    }
    KeyFieldsChoice {
        key_fields: best.map(|i| tried[i].trial.key_fields.clone()),
        chosen,
        all_fields: all.trial.replay.clone(),
        typed: picked.trial.typed.clone(),
        catching: catching(picked),
        trials: tried.into_iter().map(|t| t.trial).collect(),
    }
}

/// Chooses, for each attribute that keys `attribute`, how readily its keys are believed after only a few settlements. Replays
/// the records in the order the key memory weighs them; before each is remembered, every key its values give the
/// attribute that was seen before predicts the attribute's value as a Chinese restaurant process does — a value of weight w
/// under a key of weighted total W by w ÷ (W + α), a value not yet seen under the key by α ÷ (W + α) — and each key
/// attribute takes the α under which its keys' predictions are likeliest, with two anchoring predictions from a key seen
/// once. The keys are those the schema gives the attribute, from the values known when its suggestion would have been made;
/// the attribute's own concentrations are ignored. `memory` must be empty and configured as the one in use.
///
/// Returns a concentration for each key attribute whose keys were seen again; empty for an attribute that takes several values.
///
/// A concentration under 0.01 means each key points at one value: a reference to the very thing decided, or an attribute
/// written from the decided value itself (a copy, an identifier per value), which may be missing while the record is still
/// open. Check that such an attribute is there when an answer is asked for, or keep the record's arrival order so a replay
/// looks it up without it.
///
/// # Panics
/// When the attribute is not decided.
pub fn select_key_concentrations(
    memory: &mut KeyMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
) -> BTreeMap<String, f64> {
    assert!(
        schema.attribute(attribute).role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    let mut concentrations = BTreeMap::new();
    if schema.attribute(attribute).multiple {
        return concentrations;
    }

    // No key concentrations keeps the schema valid.
    let schema = schema.derived(attribute, |f| f.key_concentrations.clear());
    let ordered = in_settlement_order(records);

    // key attribute → (predictions of a new value, the totals predicted from), in record order.
    let mut predictions: BTreeMap<String, (u64, Vec<f64>)> = BTreeMap::new();
    for record in &ordered {
        let Some(settled) = record.values.get(attribute) else {
            continue;
        };

        memory.remove(schema.name(), &record.id); // a record settled again is not its own evidence
        let before = arrived(&schema, record, attribute, &record.values);
        for (key_field, total, weight) in
            memory.key_totals(&Lookup::new(&schema, attribute, &before), settled)
        {
            let (unseen, totals) = predictions.entry(key_field).or_default();
            totals.push(total);
            if weight == 0.0 {
                *unseen += 1;
            }
        }

        memory.put_for(&schema, record, attribute);
    }

    for (key_field, (unseen, totals)) in predictions {
        concentrations.insert(key_field, likeliest(unseen, &totals));
    }

    concentrations
}

/// The concentration α under which `unseen` new values among predictions from keys of weighted totals `totals`, with the
/// two anchoring predictions from a key seen once, are likeliest: the root of (unseen + 1) ÷ α = Σ 1 ÷ (W + α) +
/// 2 ÷ (1 + α), found by halving on a log scale, 200 times.
fn likeliest(unseen: u64, totals: &[f64]) -> f64 {
    let (mut low, mut high) = (1e-9_f64, 1e9_f64);
    for _ in 0..200 {
        let mid = (low * high).sqrt();
        let mut sum = 2.0 / (1.0 + mid);
        for total in totals {
            sum += 1.0 / (total + mid);
        }

        if (unseen + 1) as f64 > mid * sum {
            low = mid;
        } else {
            high = mid;
        }
    }

    (low * high).sqrt()
}

/// Experimental. One decision a judge outside Gil — a model, a rule, a person's score — made about a case a person later
/// settled: how sure the judge was of its best value, and whether that value was the one settled. A judge that gave no
/// candidate has `score` `None`; it still counts as a decision asked.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ScoredDecision {
    /// Names the case; decisions settled at the same instant are taken in the scalar order of their ids.
    pub id: String,
    /// When the case was settled, in the same ticks as [`crate::schema::Record::settled_at`]; decisions are replayed in
    /// this order.
    pub settled_at: i64,
    /// How sure the judge was of its best value, on the judge's own scale, higher meaning surer; `None` when it gave no
    /// candidate.
    #[cfg_attr(feature = "serde", serde(default))]
    pub score: Option<f64>,
    /// Whether the judge's best value was the settled one. Not read when `score` is `None`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub right: bool,
    /// How many decisions this one counts as: 1, or one ÷ its draw probability for a case drawn for a check the judge
    /// did not see settled.
    #[cfg_attr(feature = "serde", serde(default = "one_decision"))]
    pub weight: f64,
}

#[cfg(feature = "serde")]
fn one_decision() -> f64 {
    1.0
}

impl ScoredDecision {
    /// Whether the selection can read this decision: why not, when its score is not finite or its weight is not
    /// positive and finite. [`select_score_threshold`] panics on what this refuses.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.score.is_none_or(f64::is_finite) {
            return Err("a score must be finite");
        }
        if !(self.weight > 0.0 && self.weight.is_finite()) {
            return Err("a weight must be positive and finite");
        }
        Ok(())
    }

    /// A decision that counts once.
    pub fn new(id: impl Into<String>, settled_at: i64, score: Option<f64>, right: bool) -> Self {
        Self {
            id: id.into(),
            settled_at,
            score,
            right,
            weight: 1.0,
        }
    }

    /// The same decision counting as `weight` decisions.
    #[must_use]
    pub fn weighted(mut self, weight: f64) -> Self {
        self.weight = weight;
        self
    }
}

/// Experimental. Chooses the threshold for a judge outside Gil from nothing but its scores and what people settled: the
/// decisions are replayed in settlement order, and the threshold, its precision, answer rate and promise come out as
/// [`select_layers`] gives them for a memory layer — the lowest score down to which every band of answers met
/// `choice.target_precision`, resting on at least `choice.minimum_answered` independent answers, the promise being that of
/// the latest [`RECENT_RECORDS`] decisions at one standard error. A decision with no score counts as asked and not
/// answered. `choice.counting` and `choice.uncounted_batches` are not read: the caller passes the decisions that count. The judge's answers are admitted
/// as trusted ([`crate::decider::ExternalCandidate::trusted`]) at or above the chosen threshold, and the promise is the
/// one to show beside them.
///
/// The score is the judge's own: nothing here assumes it is a probability, only that a higher one is more often right.
/// Choosing a threshold for a judge is not choosing how often to check it or where to send the cases it will not answer.
///
/// # Panics
/// When `choice.target_precision` is outside (0, 1], `choice.minimum_answered` is 0, a score is not finite, or a weight
/// is not positive and finite.
pub fn select_score_threshold(decisions: &[ScoredDecision], choice: Choice) -> ThresholdReplay {
    choice.check();
    for decision in decisions {
        if let Err(reason) = decision.validate() {
            panic!("{reason}");
        }
    }

    let (answers, lookup_weight) = score_answers(decisions);
    fit_recent(
        &answers,
        decisions.len(),
        lookup_weight,
        decisions.len(),
        choice.target_precision,
        choice.minimum_answered,
    )
}

/// The choice of a given threshold for a judge's decisions, as [`select_score_threshold`] would describe it.
fn score_choice(
    decisions: &[ScoredDecision],
    threshold: f64,
    minimum_answered: usize,
) -> Option<ThresholdChoice> {
    let (answers, lookup_weight) = score_answers(decisions);
    at(
        &answers,
        decisions.len(),
        lookup_weight,
        decisions.len(),
        threshold,
        minimum_answered,
    )
}

/// A judge's decisions as a layer's answers, in settlement order, and the weight of all that were asked.
fn score_answers(decisions: &[ScoredDecision]) -> (Vec<Answer>, f64) {
    let mut ordered: Vec<&ScoredDecision> = decisions.iter().collect();
    ordered.sort_by(|a, b| {
        a.settled_at
            .cmp(&b.settled_at)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut answers: Vec<Answer> = Vec::new();
    let mut lookup_weight = 0.0_f64;
    for (index, decision) in ordered.iter().enumerate() {
        lookup_weight += decision.weight;
        if let Some(score) = decision.score {
            answers.push(Answer {
                score,
                correct: decision.right,
                weight: decision.weight,
                order: index + 1,
                key: None,
                caught: false,
                missed: false,
            });
        }
    }
    (answers, lookup_weight)
}

/// Experimental. The decisions a judge outside Gil made about `attribute`, read from settled records for
/// [`select_score_threshold`]: every record whose `attribute` was settled with the judge's answer in view
/// ([`Record::sources`] is [`crate::decider::Source::External`]), carrying the judge's score ([`Record::scores`]) and
/// the value it suggested ([`Record::suggested`]), and settled by a person who took it ([`SettlementKind::Accept`]),
/// changed it ([`SettlementKind::Correct`]) or, not having seen it, settled the case again ([`SettlementKind::Check`]).
/// `right` is whether the suggested value is the settled one; a check counts as one ÷ the probability it was drawn with
/// ([`Record::probabilities`]), the others as one.
///
/// A record is left out when the judge's score, its suggested value or its settled value is missing, the score is not
/// finite, a check has no valid probability, or the answer was rejected, entered, filled or kept as another's — what
/// the judge got right or wrong is then not known. The decisions are those the judge *answered*: a case it was asked
/// and gave no candidate for leaves no trace in a record, so the answer rate the threshold reports is among answered
/// cases unless the caller adds those as `ScoredDecision::new(id, settled_at, None, false)`. A record settled again
/// under the same id appears once for each time it was written: pass the records that count.
///
/// A record keeps the judge's score only for an answer that was shown, and an answer is shown only at or above the
/// threshold in use — so the records of a system running on a threshold hold no score below it, and a threshold chosen
/// from them can stay or rise but never find that a lower one would also hold the target. To let it go lower, keep the
/// judge's candidate and score on a sample of the cases it gave below the threshold too, settled by a person who saw
/// it or drawn as checks with the probability they were drawn with: a record written so counts like any other.
pub fn scored_decisions(records: &[Record], attribute: &str) -> Vec<ScoredDecision> {
    records
        .iter()
        .filter_map(|record| judged(record, attribute))
        .map(|d| {
            ScoredDecision::new(
                d.id,
                d.settled_at,
                d.score,
                d.value.as_ref() == Some(&d.settled),
            )
            .weighted(d.weight)
        })
        .collect()
}

/// What a judge outside Gil answered for `attribute` of `record` and what was settled, when both are known — the records
/// [`scored_decisions`] reads.
fn judged(record: &Record, attribute: &str) -> Option<JudgedDecision> {
    if record.sources.get(attribute) != Some(&crate::decider::Source::External) {
        return None;
    }
    let score = *record.scores.get(attribute)?;
    if !score.is_finite() {
        return None;
    }
    let shown = record.suggested.get(attribute)?;
    let settled = record.values.get(attribute)?;
    let weight = match record.settlements.get(attribute)? {
        SettlementKind::Accept | SettlementKind::Correct => 1.0,
        SettlementKind::Check => record.check_weight(attribute)?,
        _ => return None,
    };
    Some(JudgedDecision {
        id: record.id.clone(),
        settled_at: record.settled_at,
        score: Some(score),
        value: Some(shown.clone()),
        settled: settled.clone(),
        weight,
    })
}

/// Experimental. One decision a judge outside Gil made about a case a person later settled, with the values themselves:
/// which value the judge gave and which was settled, so that [`select_held_threshold`] can tell an answer that missed a
/// value to catch from one that was wrong otherwise. A judge that gave no candidate has neither `score` nor `value`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct JudgedDecision {
    /// Names the case; decisions settled at the same instant are taken in the scalar order of their ids.
    pub id: String,
    /// When the case was settled, in the same ticks as [`crate::schema::Record::settled_at`].
    pub settled_at: i64,
    /// How sure the judge was of its value, on the judge's own scale, higher meaning surer.
    #[cfg_attr(feature = "serde", serde(default))]
    pub score: Option<f64>,
    /// The judge's best value.
    #[cfg_attr(feature = "serde", serde(default))]
    pub value: Option<String>,
    /// The value the case was settled with.
    pub settled: String,
    /// How many decisions this one counts as, as [`ScoredDecision::weight`].
    #[cfg_attr(feature = "serde", serde(default = "one_decision"))]
    pub weight: f64,
}

impl JudgedDecision {
    /// Whether the selection can read this decision: why not, when its score is not finite, it has a score without a
    /// value or a value without a score, or its weight is not positive and finite.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.score.is_some() != self.value.is_some() {
            return Err("a score and the value it was given to go together");
        }
        if !self.score.is_none_or(f64::is_finite) {
            return Err("a score must be finite");
        }
        if !(self.weight > 0.0 && self.weight.is_finite()) {
            return Err("a weight must be positive and finite");
        }
        Ok(())
    }
}

/// How many standard errors above the measured share of missed values [`select_held_threshold`] holds under its ceiling —
/// as [`POOLED_STANDARD_ERRORS`], more than the one a promise of precision is lowered by: a value missed is what the
/// attribute said must not happen.
pub const MISS_STANDARD_ERRORS: f64 = 1.645;

/// Experimental. The threshold [`select_held_threshold`] chose, and what each of its two conditions said alone.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct HeldReplay {
    /// The threshold that keeps both — the higher of the two — with its precision, answer rate and promise; `None` when
    /// either does not stand, or too few answers are left at it.
    pub chosen: Option<ThresholdChoice>,
    /// The share of the cases settled with a value to catch that the answers at `chosen` gave another value — among all
    /// such cases, answered or not.
    pub missed: Option<f64>,
    /// The share of missed values to promise beside `chosen`: the upper end of the Wilson score interval of `missed` at
    /// [`MISS_STANDARD_ERRORS`]. At most the ceiling.
    pub miss_promise: Option<f64>,
    /// How many independent cases were settled with a value to catch. With none missed, a ceiling `c` still takes about
    /// 2.7 ÷ `c` of them: 52 for 0.05.
    pub effective_to_catch: f64,
    /// The lowest score down to which the share missed is held under the ceiling; `None` when no score does.
    pub miss_threshold: Option<f64>,
    /// The choice for precision alone, as [`select_score_threshold`] gives it.
    pub precision: ThresholdReplay,
}

/// Experimental. Chooses the threshold for a judge outside Gil on records held back because a value the attribute must
/// not miss was settled under their keys ([`crate::schema::Attribute::must_catch`]): the lowest score at which its
/// answers keep `choice.target_precision`, as [`select_score_threshold`] holds it, *and* miss at most `miss_ceiling` of
/// the values in `must_catch` — a case settled with one of them and answered with a value that is none of them is a miss.
/// A judge that is right nine times in ten can still miss most of a value that is rare, so precision alone does not say.
///
/// `decisions` are those made on such records and no others ([`held_decisions`] reads them from settled records); a
/// judge's decisions elsewhere say nothing of it. The judge's answers are admitted as trusted
/// ([`crate::decider::ExternalCandidate::trusted`]) at or above the chosen threshold where [`crate::decider::Answer::caught`]
/// is set and the attribute asks ([`crate::schema::Attribute::ask_when_caught`]).
///
/// The ceiling is the caller's to set: how often a person settling the same cases misses is the share to compare it with.
///
/// # Panics
/// When `choice` is out of range as for [`select_score_threshold`], `must_catch` is empty, `miss_ceiling` is outside
/// (0, 1), or a decision is one [`JudgedDecision::validate`] refuses.
pub fn select_held_threshold(
    must_catch: &[String],
    decisions: &[JudgedDecision],
    choice: Choice,
    miss_ceiling: f64,
) -> HeldReplay {
    assert!(!must_catch.is_empty(), "no value to catch is named");
    assert!(
        miss_ceiling > 0.0 && miss_ceiling < 1.0,
        "the ceiling on missed values must lie between 0 and 1"
    );
    for decision in decisions {
        if let Err(reason) = decision.validate() {
            panic!("{reason}");
        }
    }
    let scored: Vec<ScoredDecision> = decisions
        .iter()
        .map(|d| {
            ScoredDecision::new(
                d.id.clone(),
                d.settled_at,
                d.score,
                d.value.as_ref() == Some(&d.settled),
            )
            .weighted(d.weight)
        })
        .collect();
    let precision = select_score_threshold(&scored, choice);

    let to_catch: Vec<&JudgedDecision> = decisions
        .iter()
        .filter(|d| must_catch.contains(&d.settled))
        .collect();
    let (weight, squares) = to_catch.iter().fold((0.0_f64, 0.0_f64), |(w, s), d| {
        (w + d.weight, s + d.weight * d.weight)
    });
    let effective = if weight > 0.0 {
        weight * weight / squares
    } else {
        0.0
    };
    let missed_at = |threshold: f64| -> f64 {
        to_catch
            .iter()
            .filter(|d| d.score.is_some_and(|s| s >= threshold))
            .filter(|d| d.value.as_ref().is_some_and(|v| !must_catch.contains(v)))
            .map(|d| d.weight)
            .sum::<f64>()
            / weight
    };
    let promised_at = |threshold: f64| {
        1.0 - lower_at(1.0 - missed_at(threshold), effective, MISS_STANDARD_ERRORS)
    };

    // The share missed only grows as the threshold falls, so the scores that keep the ceiling are the highest ones.
    let mut scores: Vec<f64> = decisions.iter().filter_map(|d| d.score).collect();
    scores.sort_by(|a, b| b.total_cmp(a));
    scores.dedup();
    let kept = if effective > 0.0 {
        scores.partition_point(|&s| promised_at(s) <= miss_ceiling)
    } else {
        0
    };
    let miss_threshold = kept.checked_sub(1).map(|last| scores[last]);

    let chosen = match (&precision.chosen, miss_threshold) {
        (Some(choice), Some(low)) if low <= choice.threshold => Some(choice.clone()),
        (Some(_), Some(low)) => score_choice(&scored, low, choice.minimum_answered)
            .filter(|c| c.effective_answered >= choice.minimum_answered as f64),
        _ => None,
    };
    HeldReplay {
        missed: chosen.as_ref().map(|c| missed_at(c.threshold)),
        miss_promise: chosen.as_ref().map(|c| promised_at(c.threshold)),
        chosen,
        effective_to_catch: effective,
        miss_threshold,
        precision,
    }
}

/// Experimental. The decisions a judge outside Gil made about `attribute` on records held back by a value to catch, for
/// [`select_held_threshold`]. The records are replayed in settlement order, and each is kept when a value the attribute
/// must not miss had been settled under its keys before it — what [`crate::decider::Answer::caught`] said then — and the
/// judge's answer and its rightness are known from it, as [`scored_decisions`] reads them. `memory` must be empty and
/// configured as the one in use.
///
/// As there, a system running on a threshold keeps no score below it, and a case the judge gave no candidate for leaves
/// no trace: keep the judge's answer on a sample of the held records settled without it too.
///
/// # Panics
/// When the attribute is not decided, or names no value to catch.
pub fn held_decisions(
    memory: &mut KeyMemory,
    schema: &Schema,
    attribute: &str,
    records: &[Record],
) -> Vec<JudgedDecision> {
    let definition = schema.attribute(attribute);
    assert!(
        definition.role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    assert!(
        definition
            .must_catch
            .as_ref()
            .is_some_and(|m| !m.is_empty()),
        "'{attribute}' names no value to catch"
    );

    let mut held = Vec::new();
    for record in &in_settlement_order(records) {
        if !record.values.contains_key(attribute) {
            continue;
        }

        memory.remove(schema.name(), &record.id); // a record settled again is not its own evidence
        if let Some(decision) = judged(record, attribute) {
            let before = arrived(schema, record, attribute, &record.values);
            let before_sets = arrived(schema, record, attribute, &record.sets);
            if memory.catches(&Lookup::new(schema, attribute, &before).sets(&before_sets)) {
                held.push(decision);
            }
        }
        memory.put_for(schema, record, attribute);
    }

    held
}

#[cfg(test)]
mod tests {
    use super::{Choice, ReplayState, Replaying, ThresholdRule, carry_on, layers};
    use super::{fnv1a, intraclass};
    use crate::decision_record::DecisionRecord;
    use crate::key_memory::KeyMemory;
    use crate::lexical_memory::LexicalMemory;
    use crate::schema::{Attribute, AttributeRole, Record, Schema};
    use std::collections::BTreeMap;

    /// Records alike in their products and apart in their summaries, some settled again later under the same id.
    fn settled(n: usize) -> Vec<Record> {
        let teams = ["network", "billing", "hardware", "auth"];
        let words = [
            "vpn drops",
            "invoice twice",
            "screen broken",
            "password reset",
            "slow link",
            "refund",
        ];
        (0..n)
            .map(|i| {
                let id = if i % 9 == 8 {
                    format!("t{}", i / 3)
                } else {
                    format!("t{i}")
                };
                let team = teams[(i * 7 + i / 5) % teams.len()];
                Record {
                    id,
                    values: BTreeMap::from([
                        ("product".into(), format!("p{}", i % 5)),
                        (
                            "summary".into(),
                            format!("{} {}", words[(i * 3) % words.len()], i % 4),
                        ),
                        ("team".into(), team.into()),
                    ]),
                    settled_at: 1_000 + i as i64,
                    ..Record::default()
                }
            })
            .collect()
    }

    #[test]
    fn a_replay_carried_on_is_the_replay_from_the_start() {
        let schema = Schema::new(
            "ticket",
            vec![
                Attribute::new("product", AttributeRole::Observed),
                Attribute::new("summary", AttributeRole::Observed),
                Attribute::new("team", AttributeRole::Decided),
            ],
        )
        .expect("a valid schema");
        let records = settled(600);
        let choice = Choice {
            target_precision: 0.8,
            minimum_answered: 10,
            counting: None,
            uncounted_batches: &[],
        };
        let definition = schema.attribute("team");

        let run = |parts: &[&[Record]]| {
            let (mut keys, mut memory, mut state) = (
                KeyMemory::default(),
                LexicalMemory::default(),
                ReplayState::default(),
            );
            let mut lines: Vec<String> = Vec::new();
            for part in parts {
                let mut sink = |r: &DecisionRecord| lines.push(format!("{r:?}"));
                carry_on(
                    &mut state,
                    &mut keys,
                    &mut memory,
                    &schema,
                    "team",
                    part,
                    super::Counted::default(),
                    Replaying::Values(&mut sink),
                );
            }
            let chosen = layers(
                &state.steps,
                state.order,
                definition,
                choice,
                ThresholdRule::EveryBand,
            );
            (format!("{chosen:?}"), lines)
        };
        let whole = run(&[&records]);
        for at in [1, 37, 300, 599] {
            assert_eq!(
                run(&[&records[..at], &records[at..]]),
                whole,
                "split at {at}"
            );
        }
        assert_eq!(
            run(&[&records[..100], &records[100..400], &records[400..]]),
            whole
        );
    }

    #[test]
    #[should_panic(expected = "settled after those replayed")]
    fn a_replay_is_not_carried_on_with_earlier_records() {
        let schema = Schema::new(
            "ticket",
            vec![
                Attribute::new("summary", AttributeRole::Observed),
                Attribute::new("team", AttributeRole::Decided),
            ],
        )
        .expect("a valid schema");
        let records = settled(20);
        let (mut keys, mut memory, mut state) = (
            KeyMemory::default(),
            LexicalMemory::default(),
            ReplayState::default(),
        );
        let mut ignore = |_: &DecisionRecord| {};
        carry_on(
            &mut state,
            &mut keys,
            &mut memory,
            &schema,
            "team",
            &records[10..],
            super::Counted::default(),
            Replaying::Values(&mut ignore),
        );
        carry_on(
            &mut state,
            &mut keys,
            &mut memory,
            &schema,
            "team",
            &records[..10],
            super::Counted::default(),
            Replaying::Values(&mut ignore),
        );
    }

    #[test]
    fn intraclass_matches_a_one_way_analysis_of_variance() {
        // Batches of (answers, matched): 1 1 1 0 · 0 0 1 · 1 1 · 0 1 0 0 0 — the same ICC(1) and n₀ as a one-way ANOVA on
        // the 0/1 values (the experiments' `batch_icc.icc1` gives 0.215697674… and 3.380952…).
        let (n0, icc) = intraclass([(4, 3), (3, 1), (2, 2), (5, 1)].into_iter());
        assert!((n0.unwrap() - 3.380_952_380_952_381).abs() < 1e-12);
        assert!((icc.unwrap() - 0.215_697_674_418_604_63).abs() < 1e-12);
        // One batch, or no answer beyond one per batch, says nothing.
        assert_eq!(intraclass([(5, 2)].into_iter()), (None, None));
        assert_eq!(intraclass([(1, 1), (1, 0)].into_iter()), (None, None));
        // Every answer alike: no variance at all, so no correlation, but a size.
        let (n0, icc) = intraclass([(3, 3), (3, 3)].into_iter());
        assert_eq!((n0, icc), (Some(3.0), None));
    }

    #[test]
    fn fnv1a_matches_the_published_vectors() {
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a("foobar"), 0x85944171f73967e8);
    }
}
