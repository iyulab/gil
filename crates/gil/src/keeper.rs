//! The promise-keeping loop as one object: settled records go in once, the decider learns them, and the thresholds are
//! chosen again when they are stale — on a replay carried on from where the last choice left it, not from the start.
//!
//! Without it a host settles each record twice (into the decider and into the records it will replay), asks
//! [`Tuning::stale`] itself, replays every record again when the choice is stale — the cost grows with the square of the
//! records — and puts the choice back on the schema in the right order. A [`Keeper`] holds the records and, for each
//! decided attribute it keeps, the replay as it stands: [`Keeper::settle`] puts records into the host's decider and into
//! the next choice, [`Keeper::stale`] says when the choice no longer stands, and [`Keeper::rechoose`] replays only the
//! records settled since and chooses again — the same thresholds, to the bit, as [`crate::replay::select_layers`] on all
//! the records. An attribute with a coarse level has the level's thresholds chosen on the same replay, after its value
//! layers' — the same, to the bit, as [`crate::replay::select_coarse`] on all the records with the value thresholds just
//! chosen — so a level costs no second replay. The host answers with its decider and [`Keeper::schema`]; an answer's
//! promise is [`Keeper::tuning`]'s.
//! The decider stays the host's, so that records being filled in ([`crate::open_record::OpenRecord`]) use it as before;
//! give the keeper the same decider every time.
//!
//! Experimental: a keeper told to ([`Keep::watch_realized`]) says when the answers stopped keeping the promise
//! ([`Stale::Realized`]) — of the last [`REALIZED_WINDOW`] answers whose rightness came back, fewer right than the
//! target less [`REALIZED_MARGIN`]. It is what a revision nobody named looks like from inside: the memory answers with
//! codes whose meaning changed, and the settlements say so. Choosing again does not mend it; a keeper started on the new edition's records does.
//! A host that chooses its thresholds without a keeper asks [`stale_realized`].
//!
//! What it keeps is the choosing and the promise. Whether to check answers again, how often and where to send them stay
//! with the host. Nothing is stored outside the process: a keeper made at start-up replays the saved records once, from
//! the start.

use std::collections::{BTreeMap, VecDeque};

use crate::decider::Decider;
use crate::decision_record::DecisionRecord;
use crate::key_memory::KeyMemory;
use crate::lexical_memory::LexicalMemory;
use crate::replay::{
    Choice, Counted, LayerThresholds, ReplayState, Replaying, ThresholdRule, batch_check, carry_on,
    coarse_layers, layers,
};
use crate::schema::{AttributeRole, CoarseLevel, Record, Schema, SettlementKind};
use crate::tuning::{Settled, Stale, Tuning};

/// What a keeper chooses thresholds for — [`Choice`] with the kinds owned, and the rule.
#[derive(Clone, Debug, PartialEq)]
pub struct Keep {
    /// The precision the answers must meet, in (0, 1].
    pub target_precision: f64,
    /// The fewest independent answers a threshold may rest on, at least 1.
    pub minimum_answered: usize,
    /// The kinds of settlement whose lookups are counted — `None` counts every settlement.
    pub counting: Option<Vec<SettlementKind>>,
    /// Experimental. The batches ([`Record::batch`]) replayed into memory but not counted, as in
    /// [`Choice::uncounted_batches`]. Set before the first record is taken in: a keeper does not go back over records
    /// it has replayed when this changes.
    pub uncounted_batches: Vec<String>,
    /// How the two thresholds are chosen.
    pub rule: ThresholdRule,
    /// Experimental. Whether [`Keeper::stale`] also says when the answers stopped keeping the promise
    /// ([`Stale::Realized`]): of the last [`REALIZED_WINDOW`] answers of an attribute whose rightness came back —
    /// accepted (right), corrected (wrong), checked (right when the check agrees with the answer kept from view: the same
    /// value or, where the answer was a coarse level's class, a value of that class) — fewer than
    /// the target less [`REALIZED_MARGIN`] were right. It needs the settlement kinds: records settled with none, or
    /// filled by the host, leave it silent. The reason stands while the window stays below; choosing again does not mend
    /// a revision of the code lists, a keeper started on the new edition's records does. False never says it.
    pub watch_realized: bool,
}

/// Experimental. How many of an attribute's last answers whose rightness came back [`Keep::watch_realized`] judges.
pub const REALIZED_WINDOW: usize = 100;

/// Experimental. How far under the target the answers in the window may fall before [`Keep::watch_realized`] says so.
pub const REALIZED_MARGIN: f64 = 0.15;

impl Keep {
    /// Thresholds for `target_precision`, resting on at least ten answers, counting every settlement, by
    /// [`ThresholdRule::EveryBand`].
    pub fn new(target_precision: f64) -> Self {
        Self {
            target_precision,
            minimum_answered: 10,
            counting: None,
            uncounted_batches: Vec::new(),
            rule: ThresholdRule::EveryBand,
            watch_realized: false,
        }
    }

    /// What this keep asks a choice with — what [`Tuning::capture`] and [`Tuning::stale`] take with [`Keep::rule`].
    pub fn choice(&self) -> Choice<'_> {
        Choice {
            target_precision: self.target_precision,
            minimum_answered: self.minimum_answered,
            counting: self.counting.as_deref(),
            uncounted_batches: &self.uncounted_batches,
        }
    }
}

/// Experimental. Whether `attribute`'s answers stopped keeping the promise, from settled records and the target alone:
/// what a keeper told to watch says ([`Keep::watch_realized`]), for a host that chooses its thresholds without one.
/// [`Stale::Realized`] when, of the last [`REALIZED_WINDOW`] answers whose rightness came back, fewer than
/// `target_precision` less [`REALIZED_MARGIN`] were right; `None` while they were not, or are fewer.
///
/// The records may come in any order: the last answers are those settled last. `schema` is the one they were settled
/// on. Every record given is judged, so leave out those whose answers the promise does not cover; ask for each attribute
/// in turn.
///
/// # Panics
/// When `attribute` is not a decided attribute of `schema`, or the target is outside (0, 1].
pub fn stale_realized<'a>(
    schema: &Schema,
    attribute: &str,
    records: impl IntoIterator<Item = &'a Record>,
    target_precision: f64,
) -> Option<Stale> {
    Keep::new(target_precision).choice().check();
    assert!(
        schema.attribute(attribute).role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    let mut records: Vec<&Record> = records.into_iter().collect();
    records.sort_by(|a, b| (a.settled_at, &a.id).cmp(&(b.settled_at, &b.id)));
    fell_short(
        schema,
        attribute,
        records.into_iter().rev(),
        target_precision,
    )
}

/// Whether the answer in view when `attribute` of `record` was settled was right, as its settlement kind says; `None`
/// when the kind says nothing about it.
fn verdict(record: &Record, attribute: &str, level: Option<&CoarseLevel>) -> Option<bool> {
    match record.settlements.get(attribute)? {
        SettlementKind::Accept => Some(true),
        SettlementKind::Correct => Some(false),
        SettlementKind::Check => {
            record.check_weight(attribute)?;
            record.agrees(attribute, level)
        }
        _ => None,
    }
}

/// Experimental. How the last answers to the records settled as one value came back ([`realized_values`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RealizedValue {
    /// The settled value.
    pub value: String,
    /// How many of the last `judged` answers to records settled as it were right.
    pub right: usize,
    /// How many answers were judged: the last [`REALIZED_VALUE_WINDOW`], or as many as there were.
    pub judged: usize,
    /// How many more records settled as it keep an answer ([`Record::suggested`]) that nothing says was right or wrong: the
    /// record names no settlement kind for the attribute, or one that does not tell. When every record of a value is
    /// counted here, `right` and `judged` are 0 and say nothing about it.
    pub unjudged: usize,
    /// The answer most often given in its place among them; `None` when none was wrong, or no record kept the answer.
    /// Ties go to the first in value order.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub given_instead: Option<String>,
    /// How many of the records with a value for the attribute were settled before the first settled as this one.
    pub before: usize,
    /// How many were settled from that first one on, itself among them. While `before` is the larger, most of what the
    /// memory holds was settled when the value was not yet in use.
    pub since: usize,
}

/// Experimental. How many of the last judged answers to the records settled as one value [`realized_values`] reads.
pub const REALIZED_VALUE_WINDOW: usize = 30;

/// Experimental. How `attribute`'s answers came back, value by settled value, in value order: a promise is an average
/// over an attribute's values, and the records settled as one of them can be answered wrongly nearly every time while
/// the average holds — a value that has just come into use most of all, for the memory still answers its records with
/// the values used before it. Rightness is read as [`stale_realized`] reads it, from the settlement kind
/// ([`Record::settlements`]): an answer whose record names none is counted as unjudged, not as right. A value none of
/// whose records keeps an answer is not listed, and the records may come in any order.
///
/// A low share alone does not say that something changed: an attribute's rare values are often answered with its common
/// ones all along. Read it with `before` and `since`.
///
/// # Panics
/// When `attribute` is not a decided attribute of `schema`.
pub fn realized_values<'a>(
    schema: &Schema,
    attribute: &str,
    records: impl IntoIterator<Item = &'a Record>,
) -> Vec<RealizedValue> {
    assert!(
        schema.attribute(attribute).role == AttributeRole::Decided,
        "'{attribute}' is not a decided attribute"
    );
    let mut records: Vec<&Record> = records.into_iter().collect();
    records.sort_by(|a, b| (a.settled_at, &a.id).cmp(&(b.settled_at, &b.id)));
    by_value(schema, attribute, records.into_iter())
}

/// One value's tally while [`by_value`] goes through the records.
struct ValueTally<'a> {
    before: usize,
    unjudged: usize,
    last: VecDeque<(bool, Option<&'a str>)>,
}

/// [`realized_values`] on records in settlement order.
fn by_value<'a>(
    schema: &Schema,
    attribute: &str,
    records: impl Iterator<Item = &'a Record>,
) -> Vec<RealizedValue> {
    let level = schema.attribute(attribute).coarse.as_ref();
    let mut settled = 0;
    let mut values: BTreeMap<&str, ValueTally> = BTreeMap::new();
    for record in records {
        let Some(value) = record.values.get(attribute) else {
            continue;
        };
        let tally = values.entry(value).or_insert_with(|| ValueTally {
            before: settled,
            unjudged: 0,
            last: VecDeque::new(),
        });
        settled += 1;
        if let Some(right) = verdict(record, attribute, level) {
            if tally.last.len() == REALIZED_VALUE_WINDOW {
                tally.last.pop_front();
            }
            let answer = record.suggested.get(attribute).map(String::as_str);
            tally.last.push_back((right, answer));
        } else if record.suggested.contains_key(attribute)
            && !matches!(
                record.settlements.get(attribute),
                Some(SettlementKind::AcceptOther | SettlementKind::CorrectOther)
            )
        {
            tally.unjudged += 1;
        }
    }
    values
        .into_iter()
        .filter(|(_, tally)| !tally.last.is_empty() || tally.unjudged > 0)
        .map(|(value, tally)| {
            let mut given: BTreeMap<&str, usize> = BTreeMap::new();
            for (_, answer) in tally.last.iter().filter(|(right, _)| !right) {
                if let Some(answer) = answer {
                    *given.entry(answer).or_default() += 1;
                }
            }
            RealizedValue {
                value: value.to_owned(),
                right: tally.last.iter().filter(|(right, _)| *right).count(),
                judged: tally.last.len(),
                unjudged: tally.unjudged,
                given_instead: given
                    .into_iter()
                    .rev()
                    .max_by_key(|(_, n)| *n)
                    .map(|(answer, _)| answer.to_owned()),
                before: tally.before,
                since: settled - tally.before,
            }
        })
        .collect()
}

/// [`Stale::Realized`] for `attribute` when the first [`REALIZED_WINDOW`] judged answers of `latest_first` fall under the
/// target less [`REALIZED_MARGIN`]; `None` while they do not, or are fewer.
fn fell_short<'a>(
    schema: &Schema,
    attribute: &str,
    latest_first: impl Iterator<Item = &'a Record>,
    target_precision: f64,
) -> Option<Stale> {
    let level = schema.attribute(attribute).coarse.as_ref();
    let (mut right, mut judged) = (0, 0);
    let verdicts = latest_first.filter_map(|record| verdict(record, attribute, level));
    for verdict in verdicts.take(REALIZED_WINDOW) {
        judged += 1;
        right += usize::from(verdict);
    }
    let floor = target_precision - REALIZED_MARGIN;
    (judged == REALIZED_WINDOW && (right as f64) < floor * judged as f64).then(|| Stale::Realized {
        attribute: attribute.to_owned(),
        right,
        judged,
    })
}

/// One attribute's replay as it stands: its memories, its steps, and how many of the keeper's records it has gone
/// through.
struct Replay {
    key_memory: KeyMemory,
    memory: LexicalMemory,
    state: ReplayState,
    through: usize,
    /// Where the replay stood earlier, thinning out toward the start: a record settled out of order, or taken out, has
    /// the replay go on from the last of these before it instead of from nothing.
    checkpoints: Vec<Checkpoint>,
}

/// A replay as it stood once it had gone through `through` of the keeper's records.
struct Checkpoint {
    key_memory: KeyMemory,
    memory: LexicalMemory,
    state: ReplayState,
    through: usize,
}

impl Replay {
    fn new(memory: LexicalMemory) -> Self {
        Replay {
            key_memory: KeyMemory::default(),
            memory,
            state: ReplayState::default(),
            through: 0,
            checkpoints: Vec::new(),
        }
    }

    /// Carries the replay on through the records at `order[self.through..]`. With `checkpointing`, it keeps a checkpoint
    /// of where it stood whenever it has grown by a quarter since the last, and goes through the records in steps of
    /// about that size, so that a replay started from nothing leaves checkpoints on the way.
    #[allow(clippy::too_many_arguments)]
    fn advance(
        &mut self,
        schema: &Schema,
        attribute: &str,
        records: &[Record],
        order: &[usize],
        counting: Counted,
        coarse: bool,
        checkpointing: bool,
        sink: &mut dyn FnMut(&DecisionRecord),
    ) {
        let end = order.len();
        while self.through < end {
            let mut stop = end;
            if checkpointing {
                self.checkpoint_if_grown();
                stop = (self.through + (self.through / 4 + 1).max(64)).min(end);
            }
            // Records settled together are carried on with together.
            let together = |i: usize| (records[order[i]].settled_at, &records[order[i]].id);
            while stop < end && together(stop) == together(stop - 1) {
                stop += 1;
            }
            // Records that came in in order lie side by side; any others are gathered.
            let ids = &order[self.through..stop];
            let gathered: Vec<Record>;
            let step: &[Record] = if ids.windows(2).all(|w| w[1] == w[0] + 1) {
                &records[ids[0]..=ids[ids.len() - 1]]
            } else {
                gathered = ids.iter().map(|&i| records[i].clone()).collect();
                &gathered
            };
            let replaying = if coarse {
                Replaying::Coarse(&mut *sink)
            } else {
                Replaying::Values(&mut *sink)
            };
            carry_on(
                &mut self.state,
                &mut self.key_memory,
                &mut self.memory,
                schema,
                attribute,
                step,
                counting,
                replaying,
            );
            self.through = stop;
        }
    }

    /// Keeps where the replay stands if it has gone through a quarter more records than at the last checkpoint, and
    /// thins the checkpoints to the newest two and the last of each doubling of records gone through — a few times the
    /// replay's own memory in all.
    fn checkpoint_if_grown(&mut self) {
        let grown = self
            .checkpoints
            .last()
            .is_none_or(|c| self.through * 4 >= c.through * 5);
        if self.through == 0 || !grown {
            return;
        }
        self.checkpoints.push(Checkpoint {
            key_memory: self.key_memory.clone(),
            memory: self.memory.clone(),
            state: self.state.clone(),
            through: self.through,
        });
        let octave = |c: &Checkpoint| usize::BITS - c.through.leading_zeros();
        let last = self.checkpoints.len() - 1;
        let mut i = 0;
        let checkpoints = std::mem::take(&mut self.checkpoints);
        let octaves: Vec<u32> = checkpoints.iter().map(octave).collect();
        self.checkpoints = checkpoints
            .into_iter()
            .filter(|_| {
                i += 1;
                let at = i - 1;
                at + 2 > last || octaves[at] != octaves[at + 1]
            })
            .collect();
    }

    /// Puts the replay back to its last checkpoint that `usable` accepts, dropping the later ones, or to nothing (with
    /// `fresh` as its record memory) where there is none.
    fn restore(&mut self, fresh: LexicalMemory, usable: impl Fn(&Checkpoint) -> bool) {
        match self.checkpoints.iter().rposition(usable) {
            Some(i) => {
                self.checkpoints.truncate(i + 1);
                let c = &self.checkpoints[i];
                self.key_memory = c.key_memory.clone();
                self.memory = c.memory.clone();
                self.state = c.state.clone();
                self.through = c.through;
            }
            None => *self = Replay::new(fresh),
        }
    }
}

/// The part of `record` a keeper keeps: what its replays and its realized-precision watch read — the values, how and when
/// they were settled, the check probabilities, the arrival order, batch, and the answer kept on the record (a
/// check is judged against it). What only a caller's own counts read — the layers, promises and scores in view, the
/// times, the settlers and whether the promise was displayed — is left with the caller.
fn kept(record: &Record) -> Record {
    Record {
        id: record.id.clone(),
        values: record.values.clone(),
        sets: record.sets.clone(),
        settled_at: record.settled_at,
        settlements: record.settlements.clone(),
        probabilities: record.probabilities.clone(),
        arrival: record.arrival.clone(),
        batch: record.batch.clone(),
        suggested: record.suggested.clone(),
        ..Record::default()
    }
}

/// The settled records and the replays the thresholds are chosen on, for the decided attributes of one schema that take
/// one value. A shared reference only reads, so a keeper may be shared across
/// threads while nothing changes it (it is `Sync`); a change takes exclusive access.
pub struct Keeper {
    schema: Schema,
    keep: Keep,
    threads: Option<usize>,
    records: Vec<Record>,
    /// What the choice counts of `records`: the ones outside [`Keep::uncounted_batches`], and the settlements of each
    /// attribute among them. What staleness is counted on.
    counted: Settled,
    /// The indexes of `records` in settlement order — the order the replays go through them — and the first place in it
    /// where a record has come in or gone out since the replays last went through, `usize::MAX` for none.
    order: Vec<usize>,
    changed: usize,
    /// Whether the replays keep checkpoints: from the first record that comes in or goes out of order, so that a
    /// keeper whose records come in order spends nothing on them.
    checkpointing: bool,
    replays: BTreeMap<String, Replay>,
    chosen: BTreeMap<String, LayerThresholds>,
    coarse: BTreeMap<String, LayerThresholds>,
    tuning: Tuning,
}

// The claim above, kept by the compiler: a field that is not `Sync` fails the build here.
const _: () = {
    const fn shared<T: Sync>() {}
    shared::<Keeper>();
};

impl Keeper {
    /// A keeper of `schema` with nothing settled, choosing for every decided attribute that takes one value. The
    /// thresholds `schema` holds stand until the first [`Keeper::rechoose`]; a keeper with nothing chosen is stale as
    /// soon as a record is settled.
    ///
    /// # Panics
    /// When `keep` asks for a target outside (0, 1] or fewer than one answer.
    pub fn new(schema: Schema, keep: Keep) -> Self {
        keep.choice().check();
        let counted = Settled::none(&schema);
        let tuning = Tuning::capture(&schema, counted.clone(), &keep.choice(), keep.rule);
        let mut keeper = Self {
            schema,
            keep,
            threads: None,
            records: Vec::new(),
            counted,
            order: Vec::new(),
            changed: usize::MAX,
            checkpointing: false,
            replays: BTreeMap::new(),
            chosen: BTreeMap::new(),
            coarse: BTreeMap::new(),
            tuning,
        };
        keeper.restart();
        keeper
    }

    /// The keeper with a similar-record lookup in its replays split among at most `threads` threads — see
    /// [`LexicalMemory::with_threads`]. The choice is the same whatever the number. Set it before settling anything.
    ///
    /// # Panics
    /// When `threads` is 0, or records were settled already.
    pub fn with_threads(mut self, threads: usize) -> Self {
        assert!(threads >= 1, "threads must be at least 1");
        assert!(
            self.records.is_empty(),
            "set the threads before settling records"
        );
        self.threads = Some(threads);
        self.restart();
        self
    }

    /// The schema as chosen: the one given, with the thresholds the last [`Keeper::rechoose`] put on its attributes.
    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    /// The last choice as a tuning, with each attribute's promises — [`Tuning::promise_of`] gives an answer's.
    pub fn tuning(&self) -> &Tuning {
        &self.tuning
    }

    /// What the last [`Keeper::rechoose`] chose for `attribute`, with how it did on the replay; `None` before the first,
    /// and for an attribute the keeper does not choose for.
    pub fn chosen(&self, attribute: &str) -> Option<&LayerThresholds> {
        self.chosen.get(attribute)
    }

    /// What the last [`Keeper::rechoose`] chose for `attribute`'s coarse level; `None` before the first, and for an
    /// attribute with no coarse level or that the keeper does not choose for.
    pub fn chosen_coarse(&self, attribute: &str) -> Option<&LayerThresholds> {
        self.coarse.get(attribute)
    }

    /// The attributes the keeper chooses thresholds for.
    pub fn attributes(&self) -> impl Iterator<Item = &str> {
        self.replays.keys().map(String::as_str)
    }

    /// How many records were settled, a record settled again counting again.
    pub fn settled(&self) -> usize {
        self.records.len()
    }

    /// How many of [`Keeper::settled`] the choice counts — those outside [`Keep::uncounted_batches`] — and what staleness
    /// is counted on: records the thresholds and promises do not rest on do not make them stale.
    pub fn counted(&self) -> usize {
        self.counted.records
    }

    /// Whether the thresholds and promises rest on `record`: not when it is of a batch left uncounted.
    fn counts(&self, record: &Record) -> bool {
        !self.keep.choice().counted().leaves_out(record)
    }

    /// Takes settled records: `decider` learns them ([`Decider::rebuild`]) and the next choice replays them. The keeper
    /// keeps its own copy of what its replays and watch read of them (not what was in view beyond the answer, the promises,
    /// scores, times or settlers), so the caller need not keep its own. Records may
    /// come in any order; one settled before the last a replay has gone through has the next choice replay from the
    /// last checkpoint before it ([`Keeper::rechoose_with`]).
    pub fn settle(&mut self, decider: &mut Decider, records: &[Record]) {
        decider.rebuild(&self.schema, records);
        let from = self.records.len();
        let choice = self.keep.choice();
        for record in records {
            self.counted.add(record, &choice);
        }
        self.records.extend(records.iter().map(kept));
        self.put_in_order(from);
    }

    /// Puts the records from `from` on into `order`, noting the first place one came in at.
    fn put_in_order(&mut self, from: usize) {
        let records = &self.records;
        let key = |i: &usize| (records[*i].settled_at, records[*i].id.as_str());
        let mut new: Vec<usize> = (from..records.len()).collect();
        new.sort_by(|a, b| key(a).cmp(&key(b)));
        let Some(first) = new.first() else { return };
        let old = std::mem::take(&mut self.order);
        // Settled after all before, as records mostly are: they go on at the end.
        if old.last().is_none_or(|last| key(last) < key(first)) {
            self.order = old;
            self.order.extend(new);
            return;
        }
        let mut merged = Vec::with_capacity(old.len() + new.len());
        let (mut i, mut j) = (0, 0);
        let mut earliest = None;
        while i < old.len() || j < new.len() {
            if j < new.len() && (i == old.len() || key(&new[j]) < key(&old[i])) {
                // Settled together with records already there, it is carried on with them.
                let mut at = merged.len();
                while at > 0 && key(&merged[at - 1]) == key(&new[j]) {
                    at -= 1;
                }
                earliest = Some(earliest.map_or(at, |e: usize| e.min(at)));
                merged.push(new[j]);
                j += 1;
            } else {
                merged.push(old[i]);
                i += 1;
            }
        }
        if let Some(place) = earliest {
            self.changed = self.changed.min(place);
            self.checkpointing = true;
        }
        self.order = merged;
    }

    /// Takes a record the host deleted out of `decider` ([`Decider::remove`]) and out of the records; the next choice
    /// replays without it, from the last checkpoint before it. The line format has no tombstone, so the host deletes the
    /// record from its own store too: a line left there is read, and learned, again at the next start.
    pub fn remove(&mut self, decider: &mut Decider, record: &str) {
        decider.remove(&self.schema, record);
        let Some(place) = self
            .order
            .iter()
            .position(|&i| self.records[i].id == record)
        else {
            return;
        };
        self.records.retain(|r| r.id != record);
        self.counted = Settled::count(&self.schema, &self.records, &self.keep.choice());
        let records = &self.records;
        self.order = (0..records.len()).collect();
        self.order.sort_by(|&a, &b| {
            (records[a].settled_at, &records[a].id).cmp(&(records[b].settled_at, &records[b].id))
        });
        self.changed = self.changed.min(place);
        self.checkpointing = true;
    }

    /// Why the last choice no longer stands, or `None` while it does — [`Tuning::stale`] on the records settled, and
    /// before it, with [`Keep::watch_realized`], the first attribute whose answers stopped keeping the promise.
    pub fn stale(&self) -> Option<Stale> {
        if self.keep.watch_realized
            && let Some(reason) = self.replays.keys().find_map(|a| self.realized(a))
        {
            return Some(reason);
        }
        self.tuning.stale(
            &self.schema,
            self.counted.clone(),
            &self.keep.choice(),
            self.keep.rule,
        )
    }

    /// [`Stale::Realized`] for `attribute`, on the records the choice counts.
    fn realized(&self, attribute: &str) -> Option<Stale> {
        let latest_first = self.order.iter().rev().map(|&i| &self.records[i]);
        fell_short(
            &self.schema,
            attribute,
            latest_first.filter(|r| self.counts(r)),
            self.keep.target_precision,
        )
    }

    /// Chooses every attribute's thresholds again on all the records settled — replaying only those settled since the
    /// last choice where it can — puts them on the schema and captures the tuning with their promises.
    ///
    /// A replay can go on only through records settled after those it has gone through. When a record has come in
    /// before them, or one has gone out, it goes back instead to where it stood at the last checkpoint before that
    /// record, or to the start where there is none. A keeper keeps checkpoints from the first such record on, and
    /// spends nothing on them until then: the first one is replayed from the start, leaving checkpoints on the way — the
    /// newest two and the last of each doubling of records gone through, two to three times the memory of the
    /// replays themselves — and later ones from the checkpoint before them. The choice is the same whichever way it was reached.
    pub fn rechoose(&mut self) -> &Tuning {
        self.rechoose_with(&mut |_| {})
    }

    /// As [`Keeper::rechoose`], handing `sink` the decision record of every record the replays go through this time, in
    /// settlement order, attribute by attribute. For an attribute with a coarse level the record says what the level made
    /// of it ([`DecisionRecord::coarse`]), with whether the value layers answered first at the thresholds the schema held
    /// when the record was replayed.
    pub fn rechoose_with(&mut self, sink: &mut dyn FnMut(&DecisionRecord)) -> &Tuning {
        // A record come in or gone out before where a replay has got to has it go on from the last checkpoint before.
        let changed = std::mem::replace(&mut self.changed, usize::MAX);
        let names: Vec<String> = self.replays.keys().cloned().collect();
        for name in names {
            if changed < self.replays[&name].through {
                let fresh = self.lexical();
                self.replays
                    .get_mut(&name)
                    .expect("a name just listed")
                    .restore(fresh, |c| c.through <= changed);
            }
        }
        let choice = self.keep.choice();
        let mut schema = self.schema.clone();
        let mut chosen = BTreeMap::new();
        let mut coarse = BTreeMap::new();
        for (attribute, replay) in &mut self.replays {
            let definition = self.schema.attribute(attribute);
            replay.advance(
                &self.schema,
                attribute,
                &self.records,
                &self.order,
                choice.counted(),
                definition.coarse.is_some(),
                self.checkpointing,
                &mut *sink,
            );
            let thresholds = layers(
                &replay.state.steps,
                replay.state.order,
                definition,
                choice,
                self.keep.rule,
            );
            let batches = batch_check(
                &replay.state.steps,
                replay.state.order,
                definition,
                choice,
                self.keep.rule,
                &thresholds,
            );
            let thresholds = LayerThresholds {
                batches,
                ..thresholds
            };
            schema = schema
                .with_layers(attribute, &thresholds)
                .expect("a chosen threshold fits the attribute it was chosen for");
            chosen.insert(attribute.clone(), thresholds);
            if definition.coarse.is_some() {
                // On the lookups the value layers leave at the thresholds just chosen.
                let values = schema.attribute(attribute);
                let level = coarse_layers(&replay.state.steps, replay.state.order, values, choice);
                schema = schema
                    .with_coarse(attribute, &level)
                    .expect("a chosen threshold fits the level it was chosen for");
                coarse.insert(attribute.clone(), level);
            }
        }

        let mut tuning = Tuning::capture(
            &schema,
            self.counted.clone(),
            &self.keep.choice(),
            self.keep.rule,
        );
        for (attribute, thresholds) in &chosen {
            tuning.promise(attribute, thresholds);
        }
        for (attribute, level) in &coarse {
            tuning.promise_coarse(attribute, level);
        }
        self.schema = schema;
        self.chosen = chosen;
        self.coarse = coarse;
        self.tuning = tuning;
        &self.tuning
    }

    /// Every replay back to the start, with empty memories.
    fn restart(&mut self) {
        let attributes: Vec<String> = self
            .schema
            .attributes()
            .iter()
            .filter(|a| a.role == AttributeRole::Decided && !a.multiple)
            .map(|a| a.name.clone())
            .collect();
        self.replays = attributes
            .into_iter()
            .map(|attribute| (attribute, Replay::new(self.lexical())))
            .collect();
    }

    fn lexical(&self) -> LexicalMemory {
        match self.threads {
            Some(threads) => LexicalMemory::default().with_threads(threads),
            None => LexicalMemory::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Keep, Keeper, REALIZED_VALUE_WINDOW, REALIZED_WINDOW, RealizedValue, realized_values,
        stale_realized,
    };
    use crate::decider::{Decider, Source};
    use crate::key_memory::KeyMemory;
    use crate::lexical_memory::LexicalMemory;
    use crate::replay::{LayerOptions, ThresholdRule, select_coarse, select_layers};
    use crate::schema::{Attribute, AttributeRole, CoarseLevel, Record, Schema, SettlementKind};
    use crate::tuning::Stale;
    use std::collections::BTreeMap;

    fn decider() -> Decider {
        Decider::new(KeyMemory::default(), Some(LexicalMemory::default()))
    }

    fn schema() -> Schema {
        Schema::new(
            "ticket",
            vec![
                Attribute::new("product", AttributeRole::Observed),
                Attribute::new("summary", AttributeRole::Observed),
                Attribute::new("team", AttributeRole::Decided),
                Attribute::new("queue", AttributeRole::Decided),
            ],
        )
        .expect("a valid schema")
    }

    /// Records alike in their products and apart in their summaries, some settled again later under the same id, some
    /// checked.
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
                let mut record = Record {
                    id,
                    values: BTreeMap::from([
                        ("product".into(), format!("p{}", i % 5)),
                        (
                            "summary".into(),
                            format!("{} {}", words[(i * 3) % words.len()], i % 4),
                        ),
                        ("team".into(), team.into()),
                        ("queue".into(), format!("q{}", (i / 2) % 3)),
                    ]),
                    settled_at: 1_000 + i as i64,
                    ..Record::default()
                };
                let kind = if i % 7 == 0 {
                    record.probabilities.insert("team".into(), 0.25);
                    SettlementKind::Check
                } else {
                    SettlementKind::Enter
                };
                record.settlements.insert("team".into(), kind);
                record
            })
            .collect()
    }

    /// The thresholds `select_layers` chooses on `records` from the start, attribute by attribute.
    fn from_the_start(keep: &Keep, records: &[Record]) -> Vec<String> {
        ["queue", "team"]
            .iter()
            .map(|attribute| {
                let chosen = select_layers(
                    &mut KeyMemory::default(),
                    &mut LexicalMemory::default(),
                    &schema(),
                    attribute,
                    records,
                    keep.choice(),
                    LayerOptions {
                        rule: keep.rule,
                        sink: None,
                        ..Default::default()
                    },
                );
                format!("{chosen:?}")
            })
            .collect()
    }

    fn of(keeper: &Keeper) -> Vec<String> {
        ["queue", "team"]
            .iter()
            .map(|a| format!("{:?}", keeper.chosen(a).expect("chosen")))
            .collect()
    }

    fn layers_of(t: &crate::replay::LayerThresholds) -> String {
        format!("{:?} {:?}", t.key, t.memory)
    }

    #[test]
    fn a_keeper_leaves_uncounted_batches_out_as_a_replay_does() {
        let mut records = settled(700);
        for record in records.iter_mut().take(300) {
            record.batch = Some("import".to_owned());
        }
        let keep = Keep {
            uncounted_batches: vec!["import".to_owned()],
            ..Keep::new(0.8)
        };
        let mut keeper = Keeper::new(schema(), keep.clone());
        let mut decider = decider();
        for part in records.chunks(150) {
            keeper.settle(&mut decider, part);
            keeper.rechoose();
        }
        let by_hand = select_layers(
            &mut KeyMemory::default(),
            &mut LexicalMemory::default(),
            &schema(),
            "team",
            &records,
            keep.choice(),
            LayerOptions {
                rule: keep.rule,
                sink: None,
                ..Default::default()
            },
        );
        assert_eq!(
            layers_of(keeper.chosen("team").expect("chosen")),
            layers_of(&by_hand)
        );
        // Counting every batch asks about more records.
        let mut counting_all = Keeper::new(schema(), Keep::new(0.8));
        let mut other = self::decider();
        counting_all.settle(&mut other, &records);
        counting_all.rechoose();
        assert!(
            counting_all.chosen("team").expect("chosen").key.lookups
                > keeper.chosen("team").expect("chosen").key.lookups
        );
    }

    #[test]
    fn what_only_a_callers_counts_read_changes_nothing_a_keeper_chooses() {
        use crate::decider::Source;
        use crate::schema::PromiseShown;
        let plain = settled(600);
        let shown: Vec<Record> = plain
            .iter()
            .map(|r| {
                let mut r = r.clone();
                r.sources.insert("team".into(), Source::KeyMemory);
                r.promises.insert("team".into(), 0.9);
                r.scores.insert("team".into(), 0.7);
                r.settle_ms.insert("team".into(), 1_200);
                r.open_ms = Some(4_000);
                r.settled_by.insert("team".into(), "person-1".into());
                r.promise_shown
                    .insert("team".into(), PromiseShown::new(true, 0.5).unwrap());
                r
            })
            .collect();
        let mut one = Keeper::new(schema(), Keep::new(0.8));
        let mut two = Keeper::new(schema(), Keep::new(0.8));
        one.settle(&mut self::decider(), &plain);
        two.settle(&mut self::decider(), &shown);
        assert_eq!(one.rechoose(), two.rechoose());
        assert_eq!(one.stale(), two.stale());
        // The copy keeps none of it.
        assert!(two.records.iter().all(|r| r.promises.is_empty()
            && r.settled_by.is_empty()
            && r.promise_shown.is_empty()
            && r.open_ms.is_none()));
    }

    #[test]
    fn rechoosing_as_records_arrive_chooses_as_a_replay_from_the_start() {
        let records = settled(700);
        for keep in [
            Keep::new(0.8),
            Keep {
                counting: Some(vec![SettlementKind::Enter, SettlementKind::Check]),
                rule: ThresholdRule::Pooled,
                ..Keep::new(0.75)
            },
        ] {
            let mut keeper = Keeper::new(schema(), keep.clone());
            let mut decider = decider();
            let mut done = 0;
            for at in [1, 40, 41, 300, 650, 700] {
                keeper.settle(&mut decider, &records[done..at]);
                done = at;
                keeper.rechoose();
                assert_eq!(
                    of(&keeper),
                    from_the_start(&keep, &records[..at]),
                    "at {at}"
                );
            }

            // The schema carries the choice, and the tuning its promises.
            let team = keeper.chosen("team").unwrap();
            let on_schema = keeper.schema().attribute("team");
            assert_eq!(
                on_schema.key_threshold,
                team.key.chosen.as_ref().map(|c| c.threshold)
            );
            assert_eq!(keeper.tuning().settled, 700);
            assert_eq!(
                keeper.tuning().promise_of("team", Source::KeyMemory),
                team.key.chosen.as_ref().map(|c| c.promise)
            );
        }
    }

    /// The schema with a coarse level on `team`: the network and the hardware teams one class, billing and auth another.
    fn coarse_schema() -> Schema {
        let mut team = Attribute::new("team", AttributeRole::Decided);
        team.coarse = Some(CoarseLevel {
            classes: Some(BTreeMap::from([
                ("network".to_owned(), "infra".to_owned()),
                ("hardware".to_owned(), "infra".to_owned()),
                ("billing".to_owned(), "account".to_owned()),
                ("auth".to_owned(), "account".to_owned()),
            ])),
            ..CoarseLevel::default()
        });
        Schema::new(
            "ticket",
            vec![
                Attribute::new("product", AttributeRole::Observed),
                Attribute::new("summary", AttributeRole::Observed),
                team,
                Attribute::new("queue", AttributeRole::Decided),
            ],
        )
        .expect("a valid schema")
    }

    #[test]
    fn a_coarse_level_is_chosen_as_a_coarse_replay_from_the_start_after_the_values() {
        // The product says the class; within it, the team is a coin the records do not show.
        let records: Vec<Record> = settled(700)
            .into_iter()
            .enumerate()
            .map(|(i, mut r)| {
                let infra = ["p0", "p1", "p2"].contains(&r.values["product"].as_str());
                let team = match (infra, (i * 13 + i / 7) % 2 == 0) {
                    (true, true) => "network",
                    (true, false) => "hardware",
                    (false, true) => "billing",
                    (false, false) => "auth",
                };
                r.values.insert("team".into(), team.into());
                r
            })
            .collect();
        let keep = Keep::new(0.8);
        let mut keeper = Keeper::new(coarse_schema(), keep.clone());
        let mut decider = decider();
        let mut done = 0;
        for at in [1, 40, 300, 700] {
            keeper.settle(&mut decider, &records[done..at]);
            done = at;
            keeper.rechoose();

            let values = select_layers(
                &mut KeyMemory::default(),
                &mut LexicalMemory::default(),
                &coarse_schema(),
                "team",
                &records[..at],
                keep.choice(),
                LayerOptions {
                    rule: keep.rule,
                    sink: None,
                    ..Default::default()
                },
            );
            let with_values = coarse_schema().with_layers("team", &values).unwrap();
            let level = select_coarse(
                &mut KeyMemory::default(),
                &mut LexicalMemory::default(),
                &with_values,
                "team",
                &records[..at],
                keep.choice(),
            );
            assert_eq!(
                format!("{:?}", keeper.chosen("team").unwrap()),
                format!("{values:?}"),
                "values at {at}"
            );
            assert_eq!(
                format!("{:?}", keeper.chosen_coarse("team").unwrap()),
                format!("{level:?}"),
                "level at {at}"
            );
            assert_eq!(
                keeper
                    .tuning()
                    .coarse_promise_of("team", crate::decider::Source::SimilarRecord),
                level.memory.chosen.as_ref().map(|c| c.promise)
            );
            let on_schema = keeper.schema().attribute("team").coarse.as_ref().unwrap();
            assert_eq!(
                on_schema.memory_threshold,
                level.memory.chosen.as_ref().map(|c| c.threshold)
            );
        }
        assert!(keeper.chosen_coarse("queue").is_none());
        assert!(
            keeper
                .chosen_coarse("team")
                .unwrap()
                .memory
                .chosen
                .is_some()
                || keeper.chosen_coarse("team").unwrap().key.chosen.is_some(),
            "the level chose something to compare"
        );
    }

    #[test]
    fn a_record_out_of_order_or_removed_replays_from_the_start() {
        let keep = Keep::new(0.8);
        let records = settled(300);
        let mut keeper = Keeper::new(schema(), keep.clone()).with_threads(2);
        let mut decider = decider();
        keeper.settle(&mut decider, &records[..200]);
        keeper.rechoose();
        // Settled late but dated early: the next choice starts again.
        let mut late = records[250].clone();
        late.settled_at = 1_050;
        late.id = "late".into();
        keeper.settle(&mut decider, &records[200..]);
        keeper.settle(&mut decider, std::slice::from_ref(&late));
        keeper.rechoose();
        let mut all = records.clone();
        all.push(late);
        assert_eq!(of(&keeper), from_the_start(&keep, &all));

        keeper.remove(&mut decider, "t10");
        keeper.rechoose();
        all.retain(|r| r.id != "t10");
        assert_eq!(of(&keeper), from_the_start(&keep, &all));
        assert_eq!(keeper.settled(), all.len());
    }

    #[test]
    fn a_record_out_of_order_or_removed_goes_on_from_a_checkpoint() {
        let records = settled(800);
        for keep in [
            Keep::new(0.8),
            Keep {
                counting: Some(vec![SettlementKind::Enter, SettlementKind::Check]),
                rule: ThresholdRule::Pooled,
                ..Keep::new(0.75)
            },
        ] {
            let mut keeper = Keeper::new(schema(), keep.clone());
            let mut decider = decider();
            let mut done = 0;
            for at in [100, 150, 230, 400, 550, 700, 800] {
                keeper.settle(&mut decider, &records[done..at]);
                done = at;
                keeper.rechoose();
            }
            assert_eq!(of(&keeper), from_the_start(&keep, &records));
            // Records settled in order leave no checkpoints.
            assert!(keeper.replays["team"].checkpoints.is_empty());

            // Records settled late: the first has the replay start again and leave checkpoints on its way, the newest
            // within a step of the end and thinning toward the start; the others, at the end, near it, in the middle,
            // near the start, before everything, go on from them.
            let mut all = records.clone();
            for (k, at) in [799, 600, 330, 120, 10, 0].into_iter().enumerate() {
                let mut late = records[at].clone();
                late.id = format!("late{k}");
                late.settled_at = records[at].settled_at;
                keeper.settle(&mut decider, std::slice::from_ref(&late));
                all.push(late);
                keeper.rechoose();
                assert_eq!(of(&keeper), from_the_start(&keep, &all), "late at {at}");
                if k == 0 {
                    let team = &keeper.replays["team"];
                    let throughs: Vec<usize> = team.checkpoints.iter().map(|c| c.through).collect();
                    assert!(throughs.len() >= 3, "checkpoints {throughs:?}");
                    assert!(throughs.windows(2).all(|w| w[0] < w[1]), "{throughs:?}");
                    assert!(*throughs.last().unwrap() * 5 >= 800 * 3, "{throughs:?}");
                }
            }
            // Several at once, the earliest deciding where the replay goes back to.
            let mut two = Vec::new();
            for (k, at) in [750, 450].into_iter().enumerate() {
                let mut late = records[at].clone();
                late.id = format!("pair{k}");
                late.settled_at = records[at].settled_at;
                two.push(late);
            }
            keeper.settle(&mut decider, &two);
            all.extend(two);
            keeper.rechoose();
            assert_eq!(of(&keeper), from_the_start(&keep, &all), "two at once");

            // Records taken out, at the end, in the middle, near the start, and again out of order after.
            for id in ["t780", "t400", "t3", "late2", "t10"] {
                keeper.remove(&mut decider, id);
                all.retain(|r| r.id != id);
                keeper.rechoose();
                assert_eq!(of(&keeper), from_the_start(&keep, &all), "without {id}");
            }
            let mut late = records[500].clone();
            late.id = "after-removal".into();
            keeper.remove(&mut decider, "t5");
            all.retain(|r| r.id != "t5");
            keeper.settle(&mut decider, std::slice::from_ref(&late));
            all.push(late);
            keeper.rechoose();
            assert_eq!(
                of(&keeper),
                from_the_start(&keep, &all),
                "removal and a late record"
            );
            assert_eq!(keeper.settled(), all.len());
        }
    }

    #[test]
    fn the_choice_is_stale_by_the_tuning_rule() {
        let records = settled(120);
        let mut keeper = Keeper::new(schema(), Keep::new(0.8));
        let mut decider = decider();
        assert_eq!(keeper.stale(), None);
        keeper.settle(&mut decider, &records[..1]);
        assert_eq!(keeper.stale(), Some(Stale::Settled { chosen: 0, now: 1 }));
        keeper.settle(&mut decider, &records[1..100]);
        keeper.rechoose();
        assert_eq!(keeper.stale(), None);
        keeper.settle(&mut decider, &records[100..109]);
        assert_eq!(keeper.stale(), None);
        keeper.settle(&mut decider, &records[109..110]);
        assert_eq!(
            keeper.stale(),
            Some(Stale::Settled {
                chosen: 100,
                now: 110
            })
        );
    }

    #[test]
    fn an_attribute_settled_more_while_the_records_are_as_many_is_stale() {
        let mut records = settled(100);
        for record in &mut records[..40] {
            record
                .settlements
                .insert("queue".into(), SettlementKind::Fill);
        }
        let keep = Keep {
            counting: Some(vec![SettlementKind::Enter, SettlementKind::Check]),
            ..Keep::new(0.8)
        };
        for record in &mut records[40..] {
            record
                .settlements
                .insert("queue".into(), SettlementKind::Enter);
        }
        let mut keeper = Keeper::new(schema(), keep);
        let mut decider = decider();
        keeper.settle(&mut decider, &records);
        keeper.rechoose();
        assert_eq!(keeper.stale(), None);
        // Records that settle `queue` as filled go, and as many that a person settled come in.
        let swapped: Vec<Record> = records[..6]
            .iter()
            .map(|r| {
                keeper.remove(&mut decider, &r.id);
                let mut again = r.clone();
                again
                    .settlements
                    .insert("queue".into(), SettlementKind::Enter);
                again
            })
            .collect();
        keeper.settle(&mut decider, &swapped);
        assert_eq!(
            keeper.stale(),
            Some(Stale::AttributeSettled {
                attribute: "queue".into(),
                chosen: 60,
                now: 66
            })
        );
        keeper.rechoose();
        assert_eq!(keeper.stale(), None);
    }

    #[test]
    fn the_decider_settled_through_the_keeper_answers_as_one_rebuilt() {
        let records = settled(200);
        let mut keeper = Keeper::new(schema(), Keep::new(0.8));
        let mut through = decider();
        keeper.settle(&mut through, &records[..120]);
        keeper.settle(&mut through, &records[120..]);
        keeper.remove(&mut through, "t10");
        let mut rebuilt = decider();
        rebuilt.rebuild(&schema(), &records);
        rebuilt.remove(&schema(), "t10");
        keeper.rechoose();
        let values = BTreeMap::from([
            ("product".to_owned(), "p3".to_owned()),
            ("summary".to_owned(), "vpn drops 2".to_owned()),
        ]);
        let answers = |d: &Decider| {
            format!(
                "{:?}",
                d.answer(keeper.schema(), "new", &values, &BTreeMap::new())
            )
        };
        assert_eq!(answers(&through), answers(&rebuilt));
    }

    #[test]
    fn several_valued_attributes_are_not_kept() {
        let mut tags = Attribute::new("tags", AttributeRole::Decided);
        tags.multiple = true;
        let mut attributes = schema().attributes().to_vec();
        attributes.push(tags);
        let keeper = Keeper::new(
            Schema::new("ticket", attributes).expect("a valid schema"),
            Keep::new(0.8),
        );
        assert_eq!(keeper.attributes().collect::<Vec<_>>(), ["queue", "team"]);
    }

    /// Records whose team answer came back as `kinds` says, in order: `true` accepted, `false` corrected.
    fn judged(from: usize, kinds: &[bool]) -> Vec<Record> {
        kinds
            .iter()
            .enumerate()
            .map(|(i, &right)| {
                let at = from + i;
                Record {
                    id: format!("j{at}"),
                    values: BTreeMap::from([
                        ("product".into(), format!("p{}", at % 5)),
                        ("team".into(), "network".into()),
                    ]),
                    settlements: BTreeMap::from([(
                        "team".into(),
                        if right {
                            SettlementKind::Accept
                        } else {
                            SettlementKind::Correct
                        },
                    )]),
                    settled_at: 1_000 + at as i64,
                    ..Record::default()
                }
            })
            .collect()
    }

    fn watching() -> Keep {
        Keep {
            watch_realized: true,
            ..Keep::new(0.8)
        }
    }

    /// `right` of `REALIZED_WINDOW`, the wrong ones first.
    fn window(right: usize) -> Vec<bool> {
        (0..REALIZED_WINDOW)
            .map(|i| i >= REALIZED_WINDOW - right)
            .collect()
    }

    #[test]
    fn a_window_under_the_target_less_the_margin_is_stale() {
        // 0.8 − 0.15 = 0.65: 64 of 100 is under, 65 is not.
        let mut keeper = Keeper::new(schema(), watching());
        let mut decider = decider();
        keeper.settle(&mut decider, &judged(0, &window(64)));
        assert_eq!(
            keeper.stale(),
            Some(Stale::Realized {
                attribute: "team".into(),
                right: 64,
                judged: 100
            })
        );

        let mut keeper = Keeper::new(schema(), watching());
        let mut decider = self::decider();
        keeper.settle(&mut decider, &judged(0, &window(65)));
        assert_eq!(
            keeper.stale(),
            Some(Stale::Settled {
                chosen: 0,
                now: 100
            })
        );
    }

    #[test]
    fn the_watch_is_silent_when_off_or_before_the_window_fills() {
        let wrong = vec![false; REALIZED_WINDOW];
        let mut keeper = Keeper::new(schema(), Keep::new(0.8));
        let mut decider = decider();
        keeper.settle(&mut decider, &judged(0, &wrong));
        keeper.rechoose();
        assert_eq!(keeper.stale(), None);

        let mut keeper = Keeper::new(schema(), watching());
        let mut decider = self::decider();
        keeper.settle(&mut decider, &judged(0, &wrong[1..]));
        keeper.rechoose();
        assert_eq!(keeper.stale(), None);

        // Settlements that say nothing about the answer leave the window as it was.
        let mut silent = judged(REALIZED_WINDOW, &wrong[..20]);
        for (i, record) in silent.iter_mut().enumerate() {
            let kind = [
                SettlementKind::Fill,
                SettlementKind::Enter,
                SettlementKind::AcceptOther,
            ][i % 3];
            record.settlements.insert("team".into(), kind);
        }
        keeper.settle(&mut decider, &silent);
        assert!(!matches!(keeper.stale(), Some(Stale::Realized { .. })));
    }

    #[test]
    fn the_watch_reads_the_answers_settled_last_whatever_order_they_came_in() {
        // A hundred corrected answers, then a hundred accepted ones: the last hundred kept the promise.
        let early = judged(0, &[false; REALIZED_WINDOW]);
        let late = judged(REALIZED_WINDOW, &[true; REALIZED_WINDOW]);
        for (first, second) in [(&early, &late), (&late, &early)] {
            let mut keeper = Keeper::new(schema(), watching());
            let mut decider = decider();
            keeper.settle(&mut decider, first);
            keeper.settle(&mut decider, second);
            assert!(!matches!(keeper.stale(), Some(Stale::Realized { .. })));
        }
    }

    #[test]
    fn the_watch_takes_a_check_of_a_class_as_right_when_a_value_of_the_class_was_settled() {
        // Every answer was the class of the network and the hardware teams, kept from view; `network` was settled.
        let mut checks = judged(0, &[true; REALIZED_WINDOW]);
        for record in &mut checks {
            record
                .settlements
                .insert("team".into(), SettlementKind::Check);
            record.suggested.insert("team".into(), "infra".into());
        }
        let mut keeper = Keeper::new(coarse_schema(), watching());
        keeper.settle(&mut decider(), &checks);
        assert!(!matches!(keeper.stale(), Some(Stale::Realized { .. })));

        for record in &mut checks {
            record.suggested.insert("team".into(), "account".into());
        }
        let mut keeper = Keeper::new(coarse_schema(), watching());
        keeper.settle(&mut decider(), &checks);
        assert!(matches!(
            keeper.stale(),
            Some(Stale::Realized { right: 0, .. })
        ));
    }

    #[test]
    fn the_watch_without_a_keeper_says_what_a_keeper_says() {
        for right in [64, 65] {
            let mut records = judged(0, &[true; 30]);
            records.extend(judged(30, &window(right)));
            let mut keeper = Keeper::new(schema(), watching());
            keeper.settle(&mut decider(), &records);
            let kept = keeper
                .stale()
                .filter(|s| matches!(s, Stale::Realized { .. }));
            assert_eq!(kept.is_some(), right == 64);
            assert_eq!(stale_realized(&schema(), "team", &records, 0.8), kept);
            records.reverse();
            assert_eq!(stale_realized(&schema(), "team", &records, 0.8), kept);
            // Another attribute of the same records has answers of its own: none here.
            assert_eq!(stale_realized(&schema(), "queue", &records, 0.8), None);
        }
    }

    /// Records settled as `value` whose answer `given` was in view: accepted when it is the value, corrected when not.
    fn answered(from: usize, n: usize, value: &str, given: &str) -> Vec<Record> {
        let mut records = judged(from, &vec![given == value; n]);
        for record in &mut records {
            record.values.insert("team".into(), value.into());
            record.suggested.insert("team".into(), given.into());
        }
        records
    }

    #[test]
    fn a_new_value_answered_with_the_old_ones_shows_by_value_while_the_average_holds() {
        // 200 right answers, then a value nobody had settled: 20 answered as `network`, 12 as `account`, 3 right, among
        // twenty times as many right ones.
        let mut records = answered(0, 200, "network", "network");
        records.extend(answered(200, 12, "platform", "account"));
        records.extend(answered(212, 20, "platform", "network"));
        records.extend(answered(232, 3, "platform", "platform"));
        records.extend(answered(235, 100, "network", "network"));
        assert_eq!(stale_realized(&schema(), "team", &records, 0.9), None);
        let expected = vec![
            RealizedValue {
                value: "network".into(),
                right: REALIZED_VALUE_WINDOW,
                judged: REALIZED_VALUE_WINDOW,
                unjudged: 0,
                given_instead: None,
                before: 0,
                since: 335,
            },
            RealizedValue {
                value: "platform".into(),
                right: 3,
                judged: REALIZED_VALUE_WINDOW,
                unjudged: 0,
                given_instead: Some("network".into()),
                before: 200,
                since: 135,
            },
        ];
        assert_eq!(realized_values(&schema(), "team", &records), expected);
        records.reverse();
        assert_eq!(realized_values(&schema(), "team", &records), expected);
    }

    #[test]
    fn a_value_with_no_answer_is_not_listed_and_ties_go_to_the_first_in_value_order() {
        let mut records = answered(0, 2, "platform", "network");
        records.extend(answered(2, 2, "platform", "account"));
        let mut typed = answered(4, 5, "queue", "queue");
        for record in &mut typed {
            record
                .settlements
                .insert("team".into(), SettlementKind::Enter);
            record.suggested.clear();
        }
        records.extend(typed);
        let found = realized_values(&schema(), "team", &records);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].given_instead.as_deref(), Some("account"));
        assert_eq!(
            (found[0].judged, found[0].before, found[0].since),
            (4, 0, 9)
        );
    }

    #[test]
    fn an_answer_nothing_judges_is_counted_rather_than_dropped() {
        let settled_with = |from, kind: Option<SettlementKind>| {
            let mut records = answered(from, 2, "platform", "network");
            for record in &mut records {
                record.settlements.clear();
                record
                    .settlements
                    .extend(kind.map(|kind| ("team".to_owned(), kind)));
            }
            records
        };
        // No settlement kind at all, and one that does not tell: listed, with nothing judged.
        let mut records = settled_with(0, None);
        records.extend(settled_with(2, Some(SettlementKind::Fill)));
        let found = realized_values(&schema(), "team", &records);
        assert_eq!(
            (found[0].right, found[0].judged, found[0].unjudged),
            (0, 0, 4)
        );
        // What the host showed in place of an answer is not one.
        let other = settled_with(0, Some(SettlementKind::CorrectOther));
        assert_eq!(realized_values(&schema(), "team", &other), []);
    }

    #[test]
    #[should_panic(expected = "'product' is not a decided attribute")]
    fn the_watch_without_a_keeper_refuses_an_attribute_that_is_not_decided() {
        stale_realized(&schema(), "product", &[], 0.8);
    }

    /// `records` of the batch `batch`.
    fn of_batch(mut records: Vec<Record>, batch: &str) -> Vec<Record> {
        for record in &mut records {
            record.batch = Some(batch.to_owned());
        }
        records
    }

    #[test]
    fn records_of_an_uncounted_batch_make_neither_staleness_nor_the_realized_watch() {
        let keep = Keep {
            uncounted_batches: vec!["import".to_owned()],
            ..watching()
        };
        // An import of 150 settlements that all say the answer was corrected, then live ones all accepted.
        let import = of_batch(judged(0, &[false; 150]), "import");
        let mut keeper = Keeper::new(schema(), keep);
        let mut decider = decider();
        keeper.settle(&mut decider, &import);
        assert_eq!((keeper.settled(), keeper.counted()), (150, 0));
        // Nothing the choice counts has come in: the empty choice stands.
        assert_eq!(keeper.stale(), None);
        keeper.rechoose();

        // 60 accepted live records are the whole window the watch can judge: fewer than 100, so it is silent, where
        // counting the import would judge 40 corrected ones with them (60 of 100) and say the promise is broken.
        keeper.settle(&mut decider, &judged(150, &[true; 60]));
        assert_eq!(keeper.stale(), Some(Stale::Settled { chosen: 0, now: 60 }));
        keeper.rechoose();
        assert_eq!(keeper.stale(), None);

        // A tenth of what the choice counts (60), not of everything settled (210).
        keeper.settle(&mut decider, &judged(210, &[true; 5]));
        assert_eq!(keeper.stale(), None);
        keeper.settle(&mut decider, &judged(215, &[true; 1]));
        assert_eq!(
            keeper.stale(),
            Some(Stale::Settled {
                chosen: 60,
                now: 66
            })
        );

        // The same records with the import not left out are what the watch reads as a broken promise.
        let mut counting = Keeper::new(schema(), watching());
        let mut other = self::decider();
        counting.settle(&mut other, &import);
        counting.settle(&mut other, &judged(150, &[true; 60]));
        assert!(matches!(counting.stale(), Some(Stale::Realized { .. })));
    }

    #[test]
    fn taking_a_record_out_takes_it_off_the_count_only_if_it_counted() {
        let keep = Keep {
            uncounted_batches: vec!["import".to_owned()],
            ..Keep::new(0.8)
        };
        let mut keeper = Keeper::new(schema(), keep);
        let mut decider = decider();
        keeper.settle(&mut decider, &of_batch(judged(0, &[true; 20]), "import"));
        keeper.settle(&mut decider, &judged(20, &[true; 30]));
        assert_eq!((keeper.settled(), keeper.counted()), (50, 30));
        keeper.remove(&mut decider, "j3");
        assert_eq!((keeper.settled(), keeper.counted()), (49, 30));
        keeper.remove(&mut decider, "j25");
        assert_eq!((keeper.settled(), keeper.counted()), (48, 29));
    }

    /// What a keeper chose and holds, in one string: the value layers, the coarse level and the tuning's promises.
    fn signature(keeper: &Keeper) -> String {
        let mut text = String::new();
        for attribute in ["queue", "team"] {
            text += &format!(
                "{attribute}: {:?} | {:?}\n",
                keeper.chosen(attribute),
                keeper.chosen_coarse(attribute)
            );
        }
        text + &format!("{:?}", keeper.tuning().attributes)
    }

    /// The options a keeper takes, every pair of them settled together: whatever a keeper has gone back over — late
    /// records, records taken out — it holds what a keeper that was given all the records at once holds, and the counts
    /// its signals rest on are the ones of the records it has.
    #[test]
    fn options_in_every_combination_agree_with_a_keeper_that_never_went_back() {
        let mut records = settled(220);
        for (i, record) in records.iter_mut().enumerate() {
            // Three batches; the middle one is left out when asked.
            record.batch = Some(format!("b{}", (i / 24) % 3));
        }
        let rules = [ThresholdRule::EveryBand, ThresholdRule::Pooled];
        let mut combinations = 0;
        for (n, rule) in rules.into_iter().enumerate() {
            for flags in 0..2_u8 {
                let keep = Keep {
                    rule,
                    uncounted_batches: if flags & 1 != 0 {
                        vec!["b1".to_owned()]
                    } else {
                        Vec::new()
                    },
                    // This one does not change what is chosen: it takes turns across the combinations.
                    watch_realized: (n + usize::from(flags)) % 2 == 0,
                    ..Keep::new(0.8)
                };
                let uncounted = |r: &Record| {
                    !keep.uncounted_batches.is_empty() && r.batch.as_deref() == Some("b1")
                };

                let mut keeper = Keeper::new(schema(), keep.clone());
                let mut decider = decider();
                let mut all: Vec<Record> = Vec::new();
                for part in records[..160].chunks(80) {
                    keeper.settle(&mut decider, part);
                    all.extend_from_slice(part);
                    keeper.rechoose();
                }
                // Late, in the middle of the stream and near its start, and then one taken out.
                for (k, at) in [130, 20].into_iter().enumerate() {
                    let mut late = records[at].clone();
                    late.id = format!("late{k}");
                    keeper.settle(&mut decider, std::slice::from_ref(&late));
                    all.push(late);
                    keeper.rechoose();
                }
                keeper.settle(&mut decider, &records[160..]);
                all.extend_from_slice(&records[160..]);
                keeper.remove(&mut decider, "t60");
                all.retain(|r| r.id != "t60");
                keeper.rechoose();

                let mut fresh = Keeper::new(schema(), keep.clone());
                fresh.settle(&mut self::decider(), &all);
                fresh.rechoose();
                let label = format!("rule {rule:?} flags {flags:#04b}");
                assert_eq!(signature(&keeper), signature(&fresh), "{label}");

                assert_eq!(keeper.settled(), all.len(), "{label}");
                assert_eq!(
                    keeper.counted(),
                    all.iter().filter(|r| !uncounted(r)).count(),
                    "{label}"
                );
                // Counting nothing that the choice does not rest on, the keeper is as stale as the tuning says.
                assert_eq!(
                    keeper.tuning().settled,
                    keeper.counted(),
                    "{label}: the tuning holds the count staleness is on"
                );
                assert!(
                    !matches!(keeper.stale(), Some(Stale::Settled { .. })),
                    "{label}: {:?}",
                    keeper.stale()
                );
                combinations += 1;
            }
        }
        assert_eq!(combinations, rules.len() * 2);
    }

    #[test]
    fn checks_count_against_the_answer_in_view() {
        let mut keeper = Keeper::new(schema(), watching());
        let mut decider = decider();
        keeper.settle(
            &mut decider,
            &judged(0, &window(70)[..REALIZED_WINDOW - 10]),
        );
        // Ten checks that disagree with the answer shown: the window is 60 of 100.
        let mut checks = judged(REALIZED_WINDOW, &[true; 10]);
        for record in &mut checks {
            record
                .settlements
                .insert("team".into(), SettlementKind::Check);
            record.probabilities.insert("team".into(), 0.1);
            record.suggested.insert("team".into(), "billing".into());
        }
        keeper.settle(&mut decider, &checks);
        assert_eq!(
            keeper.stale(),
            Some(Stale::Realized {
                attribute: "team".into(),
                right: 60,
                judged: 100
            })
        );
    }

    #[test]
    fn choosing_again_does_not_mend_it() {
        let mut keeper = Keeper::new(schema(), watching());
        let mut decider = decider();
        keeper.settle(&mut decider, &judged(0, &window(40)));
        keeper.rechoose();
        assert!(matches!(
            keeper.stale(),
            Some(Stale::Realized { right: 40, .. })
        ));
        keeper.rechoose();
        assert!(matches!(
            keeper.stale(),
            Some(Stale::Realized { right: 40, .. })
        ));

        // Right answers coming back mend the window as they push the wrong ones out.
        let mut mended = Keeper::new(schema(), watching());
        let mut decider_mended = self::decider();
        mended.settle(&mut decider_mended, &judged(0, &window(40)));
        mended.settle(&mut decider_mended, &judged(REALIZED_WINDOW, &[true; 60]));
        mended.rechoose();
        assert_eq!(mended.stale(), None);
    }
}
