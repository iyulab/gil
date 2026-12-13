//! The settled key memory: answers a decided attribute's value from how often each value was settled alongside the values
//! of the record's other attributes. Each other attribute's value is a key; a value's score is the sum over the record's
//! keys of its strength there — its weighted count over the key's weighted total plus the key attribute's concentration.
//! Recent settlements weigh more: under each key, a settlement counts `recency_decay` to the power of the settlements
//! made under the same key after it.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use crate::schema::{Attribute, AttributeRole, Record, Schema};
use crate::{hangul, text};

/// A key: another attribute and its value as the key memory keeps it — normalized and cut to the memory's key length, so
/// it may differ from the value as settled. Shown as `attribute: value`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Key {
    pub attribute: String,
    pub value: String,
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.attribute, self.value)
    }
}

/// An attribute's counts under one key, or overall when the key is `None`. A slot is shared, not copied: a record's
/// settlements are held under it in the memory's index of records and in its counts.
type Slot = Arc<SlotKey>;

#[derive(Debug, PartialEq, Eq, Hash)]
struct SlotKey {
    attribute: String,
    key: Option<Key>,
}

/// A value a record settled, and when; the time and then the record id order settlements. The value and the record are
/// shared, not copied, by every place a settlement is held — a record's settlement is under several slots, and in each
/// of them twice.
#[derive(Clone, Debug, PartialEq)]
struct Settled {
    value: Arc<str>,
    at: i64,
    record: Arc<str>,
}

/// One value's place under a slot: its share of the weighted total, its weight, the total and its latest settlement.
#[derive(Clone, Debug)]
struct Share {
    value: String,
    share: f64,
    weight: f64,
    total: f64,
    latest: i64,
}

/// A candidate value: its score, the key that backs it most strongly (none for the attribute's overall frequency), the
/// record that settled it last under that key, and whether it is trusted.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Candidate {
    pub value: String,
    pub score: f64,
    pub evidence: Option<Key>,
    /// The record that settled the value under `evidence` last — by settlement time, then record id — leaving out the
    /// record asked about again; none with no key.
    pub record: Option<String>,
    pub trusted: bool,
}

/// The best-ranked value settled under the known keys ([`KeyMemory::first`]): its score, whether it is the value
/// asked about, the key that backs it most strongly (`attribute: value`), and whether a value the attribute must not miss was
/// settled under the known keys.
#[derive(Clone, Debug, PartialEq)]
pub struct First {
    pub score: f64,
    /// The best value.
    pub value: String,
    pub matches: bool,
    pub key: String,
    /// Whether a value the attribute must not miss was settled under the known keys — then the key layer does not answer.
    pub caught: bool,
}

/// The sets a lookup without any carries.
static NO_SETS: BTreeMap<String, Vec<String>> = BTreeMap::new();

/// What one attribute is looked up with — the key layer, the similar record layer and the replays take the same shape.
#[derive(Clone, Copy, Debug)]
pub struct Lookup<'a> {
    pub schema: &'a Schema,
    /// The attribute looked up.
    pub attribute: &'a str,
    /// The values known so far.
    pub known: &'a BTreeMap<String, String>,
    /// The values known so far of the attributes that take several.
    pub known_sets: &'a BTreeMap<String, Vec<String>>,
    /// The text typed into the attribute so far; empty text reads as none.
    pub typed: Option<&'a str>,
    /// The saved record asked about again, whose settlements are no evidence for it.
    pub excluding: Option<&'a str>,
    /// The attributes with a value, in the order their values arrived; `None` without a history. Orders the evidence an
    /// external judgement is asked with.
    pub arrival: Option<&'a [String]>,
}

impl<'a> Lookup<'a> {
    /// A lookup of `attribute` from the values known so far: no sets known, nothing typed, no record left out.
    ///
    /// # Panics
    /// When the schema has no attribute `attribute` — whatever memory holds, so an unknown name never reads as an
    /// attribute nothing was settled for.
    pub fn new(
        schema: &'a Schema,
        attribute: &'a str,
        known: &'a BTreeMap<String, String>,
    ) -> Self {
        schema.attribute(attribute);
        Self {
            schema,
            attribute,
            known,
            known_sets: &NO_SETS,
            typed: None,
            excluding: None,
            arrival: None,
        }
    }

    /// The lookup with the values known so far of the attributes that take several.
    pub fn sets(self, known_sets: &'a BTreeMap<String, Vec<String>>) -> Self {
        Self { known_sets, ..self }
    }

    /// The lookup with the text typed into the attribute so far; empty text reads as none.
    pub fn typed(self, typed: Option<&'a str>) -> Self {
        Self {
            typed: typed.filter(|t| !t.is_empty()),
            ..self
        }
    }

    /// The lookup with the order the record's values arrived in, oldest first.
    pub fn arrival(self, arrival: Option<&'a [String]>) -> Self {
        Self { arrival, ..self }
    }

    /// The lookup leaving out the settlements of `record`, a saved record asked about again.
    pub fn excluding(self, record: Option<&'a str>) -> Self {
        Self {
            excluding: record,
            ..self
        }
    }

    /// The attribute looked up.
    fn definition(&self) -> &'a Attribute {
        self.schema.attribute(self.attribute)
    }
}

/// The settled key memory. Not thread-safe.
#[derive(Clone)]
pub struct KeyMemory {
    max_key_length: usize,
    recency_decay: f64,
    schemas: HashMap<String, SchemaIndex>,
}

#[derive(Default, Clone)]
struct SchemaIndex {
    records: HashMap<String, Vec<(Slot, Settled)>>,
    values: HashMap<Slot, Counts>,
}

impl Default for KeyMemory {
    fn default() -> Self {
        Self::new(60, 0.95)
    }
}

impl KeyMemory {
    pub fn new(max_key_length: usize, recency_decay: f64) -> Self {
        assert!(max_key_length >= 1, "max_key_length must be at least 1");
        assert!(
            recency_decay > 0.0 && recency_decay <= 1.0,
            "recency_decay must be in (0, 1]"
        );
        Self {
            max_key_length,
            recency_decay,
            schemas: HashMap::new(),
        }
    }

    /// How many records with at least one settled decided attribute the schema's memory holds.
    pub fn count(&self, schema: &str) -> usize {
        self.schemas
            .get(schema)
            .map_or(0, |index| index.records.len())
    }

    /// Replaces what the record contributed with what its current values imply. An attribute that takes several values
    /// settles each of them: overall, under the record's keys, and under each of its other values — the values of one
    /// record weigh alike, as one settlement, whatever order they are listed in.
    ///
    /// # Panics
    /// When the record keeps an attribute where its kind does not belong ([`Schema::check_placement`]).
    pub fn put(&mut self, schema: &Schema, record: &Record) {
        self.put_where(schema, record, None);
    }

    /// [`KeyMemory::put`] keeping only what the record settles for `attribute` — for a replay that asks about that
    /// attribute alone, whose lookups read no other attribute's slots. The record still counts as remembered
    /// ([`KeyMemory::count`]) whenever [`KeyMemory::put`] would count it, so the replay's steps are the same to the bit;
    /// only the slots of the other attributes, which nothing in that replay reads, are not kept.
    pub(crate) fn put_for(&mut self, schema: &Schema, record: &Record, attribute: &str) {
        self.put_where(schema, record, Some(attribute));
    }

    fn put_where(&mut self, schema: &Schema, record: &Record, only: Option<&str>) {
        if let Err(misplaced) = schema.check_record(record) {
            panic!("record '{}': {misplaced}", record.id);
        }
        self.remove(schema.name(), &record.id);
        let id: Arc<str> = Arc::from(record.id.as_str());
        let mut tallies = Vec::new();
        // Whether `put` would have kept anything of the record — what makes it count as remembered.
        let mut settles_any = false;
        for attribute in schema
            .attributes()
            .iter()
            .filter(|f| f.role == AttributeRole::Decided)
        {
            let settles = if attribute.multiple {
                !elements(&record.sets, &attribute.name).is_empty()
            } else {
                record.values.contains_key(&attribute.name)
            };
            settles_any |= settles;
            if only.is_some_and(|only| only != attribute.name) {
                continue;
            }
            if attribute.multiple {
                let elements = elements(&record.sets, &attribute.name);
                let keys = self.keys(schema, attribute, &record.values, &record.sets);
                for element in &elements {
                    let settled = Settled {
                        value: Arc::from(element.as_str()),
                        at: record.settled_at,
                        record: id.clone(),
                    };
                    tallies.push((
                        Slot::new(SlotKey {
                            attribute: attribute.name.clone(),
                            key: None,
                        }),
                        settled.clone(),
                    ));
                    let mut under = keys.clone();
                    for other in elements.iter().filter(|e| *e != element) {
                        if let Some(key) = self.key_of(&attribute.name, other)
                            && !under.contains(&key)
                        {
                            under.push(key);
                        }
                    }
                    for key in under {
                        tallies.push((
                            Slot::new(SlotKey {
                                attribute: attribute.name.clone(),
                                key: Some(key),
                            }),
                            settled.clone(),
                        ));
                    }
                }

                continue;
            }

            let Some(value) = record.values.get(&attribute.name) else {
                continue;
            };

            let settled = Settled {
                value: Arc::from(value.as_str()),
                at: record.settled_at,
                record: id.clone(),
            };
            tallies.push((
                Slot::new(SlotKey {
                    attribute: attribute.name.clone(),
                    key: None,
                }),
                settled.clone(),
            ));
            for key in self.keys(schema, attribute, &record.values, &record.sets) {
                tallies.push((
                    Slot::new(SlotKey {
                        attribute: attribute.name.clone(),
                        key: Some(key),
                    }),
                    settled.clone(),
                ));
            }
        }

        if !settles_any {
            return;
        }

        let decay = self.recency_decay;
        let index = self.schemas.entry(schema.name().to_owned()).or_default();
        for (slot, settled) in &mut tallies {
            // The slot the memory already holds stands for this one, so a record's index holds no slot of its own.
            if let Some(known) = index.values.get_key_value(&*slot).map(|(k, _)| k.clone()) {
                *slot = known;
            }
            index
                .values
                .entry(slot.clone())
                .or_insert_with(|| Counts::new(decay))
                .add(settled.clone());
        }
        index.records.insert(record.id.clone(), tallies);
    }

    /// Removes what the record contributed, if anything.
    pub fn remove(&mut self, schema: &str, record: &str) {
        let Some(index) = self.schemas.get_mut(schema) else {
            return;
        };
        let Some(tallies) = index.records.remove(record) else {
            return;
        };
        for (slot, settled) in tallies {
            if let Some(counts) = index.values.get_mut(&slot) {
                counts.subtract(&settled);
                if counts.settled.is_empty() {
                    index.values.remove(&slot);
                }
            }
        }
    }

    /// The `count` values most likely for the looked-up attribute given the values known so far, best first: the values
    /// settled under the known keys by their score (with the key backing each most strongly), then the attribute's most
    /// frequently settled values by their share — only values that begin with the text typed so far, if any. The keyed
    /// values are trusted when the first one's score reaches the attribute's key threshold for that many characters typed,
    /// or the same value was already trusted with fewer of them. The settlements of the record the lookup excludes,
    /// one asked about again once saved, are no evidence for it; for an attribute that takes several values, each value on
    /// its own score, and the values already chosen in the known sets are evidence and are not offered again.
    pub fn rank(&self, q: &Lookup, count: usize) -> Vec<Candidate> {
        let q = q.typed(q.typed);
        let (typed, excluding) = (q.typed, q.excluding);
        let definition = q.definition();
        let Some(index) = self.schemas.get(q.schema.name()) else {
            return Vec::new();
        };

        let chosen: Vec<&String> = if definition.multiple {
            elements(q.known_sets, q.attribute)
        } else {
            Vec::new()
        };
        let ranked: Vec<(String, f64, Key)> = self
            .keyed(index, &q)
            .into_iter()
            .filter(|(value, _, _)| !chosen.contains(&value))
            .collect();
        let threshold = definition.key_threshold_for(typed.map_or(0, text::scalars));
        let reaches = |score: f64| threshold.is_some_and(|t| score >= t);
        let layer_trusted = ranked.first().is_some_and(|(best, score, _)| {
            reaches(*score)
                || typed.is_some_and(|typed| {
                    !definition.multiple
                        && claimed(&self.keyed(index, &q.typed(None)), definition, typed, best)
                })
        }) && !self.caught(index, &q);
        let mut candidates: Vec<Candidate> = ranked
            .into_iter()
            .take(count)
            .enumerate()
            .map(|(i, (value, score, key))| Candidate {
                record: index
                    .values
                    .get(&Slot::new(SlotKey {
                        attribute: q.attribute.to_owned(),
                        key: Some(key.clone()),
                    }))
                    .and_then(|counts| counts.latest(&value, excluding))
                    .map(|record| record.to_string()),
                value,
                score,
                evidence: Some(key),
                // One value answers an attribute that takes one value; each value whose own score reaches the threshold, a set.
                trusted: if definition.multiple {
                    reaches(score)
                } else {
                    i == 0 && layer_trusted
                },
            })
            .collect();
        let overall = Slot::new(SlotKey {
            attribute: q.attribute.to_owned(),
            key: None,
        });
        if let Some(counts) = index.values.get(&overall)
            && candidates.len() < count
        {
            for share in counts.shares(excluding).iter() {
                if candidates.len() == count {
                    break; // the rest would be cut off below — and checking each against the list made this quadratic
                }
                if definition.admits_in(&share.value, q.known, q.known_sets)
                    && begins(&share.value, typed)
                    && !chosen.contains(&&share.value)
                    && !candidates.iter().any(|c| c.value == share.value)
                {
                    candidates.push(Candidate {
                        value: share.value.clone(),
                        score: share.share,
                        evidence: None,
                        record: None,
                        trusted: false,
                    });
                }
            }
        }

        candidates.truncate(count);
        candidates
    }

    /// The score of the best-ranked value settled under the known keys, whether it is `value`, and the key that backs it
    /// most strongly — what the attribute's key threshold is compared with unless a value the attribute must not miss was settled
    /// under the known keys ([`First::caught`]). `None` when no known key was seen. Reads the lookup's schema, attribute, known
    /// values and sets; its typed text and excluded record are not taken into account.
    pub fn first(&self, q: &Lookup, value: &str) -> Option<First> {
        let index = self.schemas.get(q.schema.name())?;
        let q = q.typed(None).excluding(None);
        let caught = self.caught(index, &q);
        let ranked = self.keyed(index, &q);
        ranked.into_iter().next().map(|(best, score, key)| First {
            score,
            matches: best == value,
            value: best,
            key: format!("{}: {}", key.attribute, key.value),
            caught,
        })
    }

    /// As [`KeyMemory::first`], with none, one, … up to `longest` characters of `value` typed into the attribute: for each
    /// length, the best-ranked value that begins with that much of it and its score — or `None` when no value under the
    /// known keys does, or when a value the attribute must not miss holds the key layer back. Reads the lookup's schema, attribute,
    /// known values and sets; its own typed text and excluded record are not taken into account.
    pub fn typed(&self, q: &Lookup, value: &str, longest: usize) -> Vec<Option<(f64, String)>> {
        let mut best = vec![None; longest.min(text::scalars(value)) + 1];
        let Some(index) = self.schemas.get(q.schema.name()) else {
            return best;
        };
        let q = q.typed(None).excluding(None);
        if self.caught(index, &q) {
            return best; // the key layer does not answer here at any length
        }

        let ranked = self.keyed(index, &q);
        for (length, slot) in best.iter_mut().enumerate() {
            let typed = (length > 0).then(|| text::prefix(value, length));
            *slot = ranked
                .iter()
                .find(|(v, _, _)| begins(v, typed))
                .map(|(v, score, _)| (*score, v.clone()));
        }

        best
    }

    /// Every value settled under the known keys, best first: its score and the key that backs it most strongly
    /// (`attribute: value`) — what an attribute's coarse level adds up by class. Empty when no known key was seen. The
    /// settlements of the record the lookup excludes, one asked about again, are left out; its typed text is not
    /// taken into account.
    pub fn keyed_values(&self, q: &Lookup) -> Vec<(String, f64, Key)> {
        let Some(index) = self.schemas.get(q.schema.name()) else {
            return Vec::new();
        };
        let q = q.typed(None);
        if self.caught(index, &q) {
            return Vec::new();
        }

        self.keyed(index, &q)
    }

    /// For each key the known values give the looked-up attribute and that was seen before: the key's attribute, its weighted
    /// total and the weight `value` has under it (0 when the key has not had it) — what the next settlement under each
    /// key is predicted from. Reads the lookup's schema, attribute and known values only: its sets, typed text and excluded
    /// record are not taken into account.
    pub fn key_totals(&self, q: &Lookup, value: &str) -> Vec<(String, f64, f64)> {
        let Some(index) = self.schemas.get(q.schema.name()) else {
            return Vec::new();
        };

        let mut found = Vec::new();
        for key in self.keys(q.schema, q.definition(), q.known, &NO_SETS) {
            let slot = Slot::new(SlotKey {
                attribute: q.attribute.to_owned(),
                key: Some(key.clone()),
            });
            let Some(counts) = index.values.get(&slot) else {
                continue;
            };
            let shares = counts.shares(None);
            if let Some(first) = shares.first() {
                let own = shares
                    .iter()
                    .find(|s| s.value == value)
                    .map_or(0.0, |s| s.weight);
                found.push((key.attribute, first.total, own));
            }
        }

        found
    }

    /// Every value of an attribute that takes several settled under the known keys, best first, with the score each is compared
    /// with the attribute's key threshold on — the values already chosen (the attribute's own entry in the known sets) left out.
    /// Reads the lookup's schema, attribute, known values and sets; its typed text and excluded record are not taken into
    /// account.
    pub fn scored(&self, q: &Lookup) -> Vec<(String, f64)> {
        let Some(index) = self.schemas.get(q.schema.name()) else {
            return Vec::new();
        };
        let chosen = elements(q.known_sets, q.attribute);
        self.keyed(index, &q.typed(None).excluding(None))
            .into_iter()
            .filter(|(value, _, _)| !chosen.contains(&value))
            .map(|(value, score, _)| (value, score))
            .collect()
    }

    /// Whether a value the attribute must not miss was ever settled under a key the record has — then no layer answers the
    /// attribute for it. The settlements of the record the lookup excludes are left out; its typed text is not taken into
    /// account.
    pub fn catches(&self, q: &Lookup) -> bool {
        self.schemas
            .get(q.schema.name())
            .is_some_and(|index| self.caught(index, q))
    }

    /// Whether a value the attribute must not miss was ever settled under a key the record has — then no layer answers the
    /// attribute for it. The lookup's typed text is not read.
    fn caught(&self, index: &SchemaIndex, q: &Lookup) -> bool {
        let attribute = q.definition();
        let Some(must_catch) = attribute.must_catch.as_ref().filter(|m| !m.is_empty()) else {
            return false;
        };
        if attribute.multiple {
            return false;
        }

        self.keys(q.schema, attribute, q.known, q.known_sets)
            .into_iter()
            .any(|key| {
                let slot = Slot::new(SlotKey {
                    attribute: attribute.name.clone(),
                    key: Some(key),
                });
                index.values.get(&slot).is_some_and(|counts| {
                    counts
                        .shares(q.excluding)
                        .iter()
                        .any(|s| must_catch.contains(&s.value))
                })
            })
    }

    /// The values settled under the known keys, best first: by score, then latest settlement, then scalar order. Each
    /// carries the key it is strongest under. Values outside the attribute's domain, or not beginning with the typed text,
    /// are left out, and so are the settlements of the record the lookup excludes.
    fn keyed(&self, index: &SchemaIndex, q: &Lookup) -> Vec<(String, f64, Key)> {
        let attribute = q.definition();
        let (typed, excluding) = (q.typed, q.excluding);
        // value → (score, strongest, backing key, latest); summed in the order the keys come. `at` finds a value's entry —
        // a linear search made this quadratic in the attribute's distinct values.
        let mut scores: Vec<(String, f64, f64, Key, i64)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut keys = self.keys(q.schema, attribute, q.known, q.known_sets);
        if attribute.multiple {
            // An attribute that takes several values: its chosen values are keys for the rest.
            for element in elements(q.known_sets, &attribute.name) {
                if let Some(key) = self.key_of(&attribute.name, element)
                    && !keys.contains(&key)
                {
                    keys.push(key);
                }
            }
        }

        for key in keys {
            let slot = Slot::new(SlotKey {
                attribute: attribute.name.clone(),
                key: Some(key.clone()),
            });
            let Some(counts) = index.values.get(&slot) else {
                continue;
            };
            let concentration = attribute.concentration(&key.attribute);
            // A value outside the domain, or not beginning with the typed text, is not offered, but it still counts
            // towards its key's total.
            for share in counts.shares(excluding).iter().filter(|s| {
                attribute.admits_in(&s.value, q.known, q.known_sets) && begins(&s.value, typed)
            }) {
                let strength = share.weight / (share.total + concentration);
                match at.get(&share.value) {
                    Some(&i) => {
                        let entry = &mut scores[i];
                        if strength > entry.2 {
                            entry.2 = strength;
                            entry.3 = key.clone();
                        }
                        entry.1 += strength;
                        entry.4 = entry.4.max(share.latest);
                    }
                    None => {
                        at.insert(share.value.clone(), scores.len());
                        scores.push((
                            share.value.clone(),
                            strength,
                            strength,
                            key.clone(),
                            share.latest,
                        ));
                    }
                }
            }
        }

        scores.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(Ordering::Equal)
                .then_with(|| b.4.cmp(&a.4))
                .then_with(|| a.0.cmp(&b.0))
        });
        scores
            .into_iter()
            .map(|(value, score, _, key, _)| (value, score, key))
            .collect()
    }

    /// The keys the record's values give `attribute`: every other attribute that keys it, with a short enough value — each
    /// value of an attribute that takes several being a key of its own. Once each, in the schema's order.
    fn keys(
        &self,
        schema: &Schema,
        attribute: &Attribute,
        values: &BTreeMap<String, String>,
        sets: &BTreeMap<String, Vec<String>>,
    ) -> Vec<Key> {
        let mut keys: Vec<Key> = Vec::new();
        let mut add = |key: Option<Key>| {
            if let Some(key) = key
                && !keys.contains(&key)
            {
                keys.push(key);
            }
        };
        for evidence in schema
            .attributes()
            .iter()
            .filter(|e| schema.keys(&e.name, &attribute.name))
        {
            if evidence.multiple {
                for element in elements(sets, &evidence.name) {
                    add(self.key_of(&evidence.name, element));
                }
            } else if let Some(raw) = values.get(&evidence.name) {
                add(self.key_of(&evidence.name, raw));
            }
        }

        keys
    }

    fn key_of(&self, attribute: &str, raw: &str) -> Option<Key> {
        text::key(raw, self.max_key_length).map(|value| Key {
            attribute: attribute.to_owned(),
            value,
        })
    }
}

/// One slot's settlements and their weights. Settlements arriving in order — later than the latest, or settled together
/// with it — are folded in as they come, and the shares are kept until the next change; one arriving out of order, or
/// one taken away, has the fold run again from the earliest on the next look. Either way the same settlements reach the
/// same weights to the bit. A record settles at most once under a slot ([`KeyMemory::put`] replaces what it
/// contributed) — with one value, or with several of an attribute that takes several, which weigh alike as one.
#[derive(Clone)]
struct Counts {
    recency_decay: f64,
    settled: Vec<Settled>,
    /// Settlements per record, to tell whether leaving one out changes anything.
    records: HashMap<Arc<str>, usize>,
    /// The fold of every settlement, while settlements arrive in order; none once one did not.
    fold: Option<Fold>,
    /// The fold run again from the earliest, when one was needed since the last change.
    refolded: OnceLock<Fold>,
    shares: OnceLock<Vec<Share>>,
}

impl Counts {
    fn new(recency_decay: f64) -> Self {
        Self {
            recency_decay,
            settled: Vec::new(),
            records: HashMap::new(),
            fold: Some(Fold::new(recency_decay)),
            refolded: OnceLock::new(),
            shares: OnceLock::new(),
        }
    }

    fn add(&mut self, settled: Settled) {
        self.shares = OnceLock::new();
        if self.fold.is_none() {
            self.fold = self.refolded.take();
        }
        *self.records.entry(settled.record.clone()).or_default() += 1;
        match &mut self.fold {
            Some(fold) if fold.takes_next(&settled) => fold.add(&settled),
            _ => self.forget_fold(),
        }
        self.settled.push(settled);
    }

    fn subtract(&mut self, settled: &Settled) {
        // From the end: what is settled again is mostly what was settled last.
        let Some(at) = self.settled.iter().rposition(|s| s == settled) else {
            return;
        };
        self.settled.remove(at);
        if let Some(count) = self.records.get_mut(&settled.record) {
            *count -= 1;
            if *count == 0 {
                self.records.remove(&settled.record);
            }
        }
        self.shares = OnceLock::new();
        // Taking the latest settlement away keeps the fold, to the bit; any other has it run again on the next look.
        let kept = self
            .fold
            .as_mut()
            .is_some_and(|fold| fold.take_latest(settled));
        if !kept {
            self.forget_fold();
        }
    }

    /// The record that settled `value` here last — by time, then record id — other than `excluding`.
    fn latest(&self, value: &str, excluding: Option<&str>) -> Option<&Arc<str>> {
        self.settled
            .iter()
            .filter(|s| &*s.value == value && excluding != Some(&*s.record))
            .max_by(|a, b| a.at.cmp(&b.at).then_with(|| a.record.cmp(&b.record)))
            .map(|s| &s.record)
    }

    fn forget_fold(&mut self) {
        self.fold = None;
        self.refolded = OnceLock::new();
    }

    /// Each value's share of the weighted total, largest first; ties to the one settled most recently, then to the
    /// smaller value in scalar order. Settlements are folded from the earliest: each one leaves every earlier weight one
    /// step lighter and adds its own at 1 — always the same operations in the same order, so the shares come out the same
    /// to the bit wherever they are computed. Leaving out a record that settled here folds the rest afresh, uncached.
    fn shares(&self, excluding: Option<&str>) -> Cow<'_, [Share]> {
        if let Some(excluded) = excluding.filter(|e| self.records.contains_key(*e)) {
            let rest: Vec<&Settled> = self
                .settled
                .iter()
                .filter(|s| &*s.record != excluded)
                .collect();
            return Cow::Owned(Fold::weigh(rest, self.recency_decay).shares());
        }

        Cow::Borrowed(self.shares.get_or_init(|| {
            match &self.fold {
                Some(fold) => fold.shares(),
                None => self
                    .refolded
                    .get_or_init(|| Fold::weigh(self.settled.iter().collect(), self.recency_decay))
                    .shares(),
            }
        }))
    }
}

/// The weights of settlements added from the earliest. The latest settlement weighs exactly 1 and is held apart — all of
/// it, when a record settled several values together; every earlier one is a raw amount times a common scale, so making
/// them all one step lighter is one multiplication of the scale. The raw amounts are folded back into the scale before
/// it gets too small to hold.
#[derive(Clone)]
struct Fold {
    recency_decay: f64,
    raw: HashMap<String, (f64, i64)>,
    /// The latest settlement: one record's values, settled together.
    newest: Vec<Settled>,
    raw_total: f64,
    scale: f64,
    /// What folding the settlement before the latest changed, so taking the latest away gives back the fold before it
    /// to the bit; `None` when there was none or the scale was folded back in on the way.
    undo: Option<Undo>,
}

/// The fold just before the latest settlement arrived, kept as what that arrival changed: the settlement it folded in,
/// the scale and total before, and each value's raw amount before (`None` where it had none).
#[derive(Clone)]
struct Undo {
    newest: Vec<Settled>,
    scale: f64,
    raw_total: f64,
    raw: Vec<(Arc<str>, Option<RawAmount>)>,
}

/// A value's raw amount under a fold and its latest settlement.
type RawAmount = (f64, i64);

impl Fold {
    fn new(recency_decay: f64) -> Self {
        Self {
            recency_decay,
            raw: HashMap::new(),
            newest: Vec::new(),
            raw_total: 0.0,
            scale: 1.0,
            undo: None,
        }
    }

    /// Takes `settled`, one of the latest settlement's, away. With others settled together with it the rest stay the
    /// latest; with none, the fold goes back to what it was before the latest arrived. `false` — the fold no longer
    /// stands — when `settled` is not of the latest, or there is nothing to go back to.
    fn take_latest(&mut self, settled: &Settled) -> bool {
        let Some(at) = self.newest.iter().position(|s| s == settled) else {
            return false;
        };
        if self.newest.len() > 1 {
            self.newest.remove(at);
            return true;
        }
        let Some(undo) = self.undo.take() else {
            return false;
        };
        for (value, before) in undo.raw {
            match before {
                Some(amount) => {
                    self.raw.insert(value.to_string(), amount);
                }
                None => {
                    self.raw.remove(&*value);
                }
            }
        }
        self.newest = undo.newest;
        self.scale = undo.scale;
        self.raw_total = undo.raw_total;
        true
    }

    /// Folds the settlements in the order they are weighed in: by time, then by record id.
    fn weigh(mut settled: Vec<&Settled>, recency_decay: f64) -> Self {
        settled.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.record.cmp(&b.record)));
        let mut fold = Self::new(recency_decay);
        for s in settled {
            fold.add(s);
        }
        fold
    }

    /// Whether `settled` may be added next: later than the latest settlement, or settled together with it.
    fn takes_next(&self, settled: &Settled) -> bool {
        self.newest.last().is_none_or(|last| {
            settled.at > last.at || (settled.at == last.at && *settled.record >= *last.record)
        })
    }

    fn add(&mut self, s: &Settled) {
        if let Some(last) = self.newest.last()
            && last.at == s.at
            && last.record == s.record
        {
            self.newest.push(s.clone()); // one record's values settled together weigh alike
            return;
        }

        if !self.newest.is_empty() {
            let mut undo = Undo {
                newest: self.newest.clone(),
                scale: self.scale,
                raw_total: self.raw_total,
                raw: Vec::with_capacity(self.newest.len()),
            };
            let amount = 1.0 / self.scale;
            for previous in &self.newest {
                let before = self.raw.get(&*previous.value).copied();
                if !undo.raw.iter().any(|(v, _)| *v == previous.value) {
                    undo.raw.push((previous.value.clone(), before));
                }
                let entry = self
                    .raw
                    .entry(previous.value.to_string())
                    .or_insert((0.0, previous.at));
                *entry = (entry.0 + amount, previous.at);
                self.raw_total += amount;
            }

            self.newest.clear();
            self.scale *= self.recency_decay;
            self.undo = Some(undo);
            if self.scale < 1e-150 {
                self.undo = None;
                for entry in self.raw.values_mut() {
                    entry.0 *= self.scale;
                }
                self.raw_total *= self.scale;
                self.scale = 1.0;
            }
        }

        self.newest.push(s.clone());
    }

    fn shares(&self) -> Vec<Share> {
        if self.newest.is_empty() {
            return Vec::new();
        }

        let mut weights: HashMap<&str, (f64, i64)> = self
            .raw
            .iter()
            .map(|(v, &(r, at))| (v.as_str(), (r * self.scale, at)))
            .collect();
        for s in &self.newest {
            let own = weights.get(&*s.value).map_or(0.0, |w| w.0);
            weights.insert(&s.value, (own + 1.0, s.at));
        }

        let total = self.raw_total * self.scale + self.newest.len() as f64;
        let mut shares: Vec<Share> = weights
            .into_iter()
            .map(|(value, (weight, latest))| Share {
                value: value.to_owned(),
                share: weight / total,
                weight,
                total,
                latest,
            })
            .collect();
        shares.sort_by(|a, b| {
            b.share
                .partial_cmp(&a.share)
                .unwrap_or(Ordering::Equal)
                .then_with(|| b.latest.cmp(&a.latest))
                .then_with(|| a.value.cmp(&b.value))
        });
        shares
    }
}

/// A set attribute's values, once each and in scalar order — the order a set is listed in carries no meaning.
/// Whether `value` begins with the text typed so far, ignoring case; always when none is. Korean is typed a letter at a
/// time and the last syllable may still be composing, so text with Hangul begins a value when its keystrokes begin the
/// value's.
pub fn begins(value: &str, typed: Option<&str>) -> bool {
    typed.is_none_or(|typed| {
        text::starts_with_ignoring_case(value, typed)
            || (hangul::has(typed)
                && text::starts_with_ignoring_case(
                    &hangul::keystrokes(value),
                    &hangul::keystrokes(typed),
                ))
    })
}

/// Whether `value`, the best value that begins with `typed`, was already trusted with fewer of its characters typed —
/// the best value there too, with a score that reached the threshold for that many. It is the same claim, not a new one.
fn claimed(ranked: &[(String, f64, Key)], attribute: &Attribute, typed: &str, value: &str) -> bool {
    (0..text::scalars(typed)).any(|length| {
        let prefix = (length > 0).then(|| text::prefix(typed, length));
        ranked
            .iter()
            .find(|(v, _, _)| begins(v, prefix))
            .is_some_and(|(v, score, _)| {
                v == value
                    && attribute
                        .key_threshold_for(length)
                        .is_some_and(|t| *score >= t)
            })
    })
}

fn elements<'a>(sets: &'a BTreeMap<String, Vec<String>>, attribute: &str) -> Vec<&'a String> {
    let mut elements: Vec<&String> = sets.get(attribute).into_iter().flatten().collect();
    elements.sort();
    elements.dedup();
    elements
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Attribute, AttributeRole, Schema};

    fn bits(shares: &[Share]) -> Vec<(String, u64, u64, u64, i64)> {
        shares
            .iter()
            .map(|s| {
                (
                    s.value.clone(),
                    s.share.to_bits(),
                    s.weight.to_bits(),
                    s.total.to_bits(),
                    s.latest,
                )
            })
            .collect()
    }

    /// Settlements added in order, some settled together, and taken away — mostly the latest, as settling a record
    /// again does, sometimes an earlier one: after every step the shares are those of folding what remains afresh, to
    /// the bit.
    #[test]
    fn taking_the_latest_away_keeps_the_fold_to_the_bit() {
        let mut x: u64 = 7;
        let mut draw = |below: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % below
        };
        let mut counts = Counts::new(0.97);
        let mut at = 0i64;
        let mut kept_fold = 0;
        for n in 0..3_000 {
            let step = draw(10);
            if step < 6 || counts.settled.is_empty() {
                at += 1;
                let record: Arc<str> = format!("r{n}").into();
                let together = if draw(5) == 0 { 2 } else { 1 };
                for k in 0..together {
                    counts.add(Settled {
                        value: format!("v{}", (draw(6) + k) % 7).into(),
                        at,
                        record: record.clone(),
                    });
                }
            } else {
                let which = if step < 9 {
                    counts.settled.len() - 1
                } else {
                    draw(counts.settled.len() as u64) as usize
                };
                let taken = counts.settled[which].clone();
                counts.subtract(&taken);
                kept_fold += usize::from(counts.fold.is_some());
            }
            let afresh = Fold::weigh(counts.settled.iter().collect(), 0.97).shares();
            assert_eq!(bits(&counts.shares(None)), bits(&afresh), "step {n}");
        }
        // The point of it: most removals kept the fold rather than folding again.
        assert!(kept_fold > 300, "{kept_fold}");
    }

    /// A form with two decided attributes taking one value and one taking several, records drawn so that some leave
    /// a decided attribute out — the shape where `put_for` keeps less than `put`.
    fn form() -> (Schema, Vec<Record>) {
        let mut tags = Attribute::new("tags", AttributeRole::Decided);
        tags.multiple = true;
        let schema = Schema::new(
            "desk",
            vec![
                Attribute::new("product", AttributeRole::Observed),
                Attribute::new("channel", AttributeRole::Observed),
                Attribute::new("team", AttributeRole::Decided),
                Attribute::new("area", AttributeRole::Decided),
                tags,
            ],
        )
        .unwrap();
        let mut x: u64 = 11;
        let mut draw = |below: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % below
        };
        let records = (0..600)
            .map(|n| {
                let product = draw(12);
                let mut record = Record {
                    id: format!("r{n}"),
                    settled_at: n / 3,
                    ..Record::default()
                };
                record
                    .values
                    .insert("product".into(), format!("p{product}"));
                record
                    .values
                    .insert("channel".into(), format!("c{}", draw(3)));
                if draw(5) > 0 {
                    record
                        .values
                        .insert("team".into(), format!("t{}", (product + draw(2)) % 6));
                }
                if draw(4) == 0 {
                    record
                        .values
                        .insert("area".into(), format!("a{}", product % 4));
                }
                if draw(3) > 0 {
                    let set: Vec<String> =
                        (0..1 + draw(3)).map(|_| format!("g{}", draw(5))).collect();
                    record.sets.insert("tags".into(), set);
                }
                record
            })
            .collect();
        (schema, records)
    }

    #[test]
    fn a_memory_kept_for_one_attribute_looks_that_attribute_up_as_the_whole_memory_does() {
        let (schema, records) = form();
        for attribute in ["team", "area", "tags"] {
            let mut whole = KeyMemory::default();
            let mut kept = KeyMemory::default();
            for (n, record) in records.iter().enumerate() {
                // Every tenth record is put again and every seventh taken away, as a replay going back over them does.
                whole.put(&schema, record);
                kept.put_for(&schema, record, attribute);
                if n % 10 == 9 {
                    whole.put(&schema, &records[n - 5]);
                    kept.put_for(&schema, &records[n - 5], attribute);
                }
                if n % 7 == 6 {
                    whole.remove(schema.name(), &records[n - 3].id);
                    kept.remove(schema.name(), &records[n - 3].id);
                }
                assert_eq!(whole.count(schema.name()), kept.count(schema.name()));
                let probe = &records[(n * 7 + 3) % records.len()];
                let known: BTreeMap<String, String> = probe
                    .values
                    .iter()
                    .filter(|(k, _)| k.as_str() != attribute)
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                let sets: BTreeMap<String, Vec<String>> = BTreeMap::new();
                let lookup = Lookup::new(&schema, attribute, &known).sets(&sets);
                assert_eq!(
                    whole.rank(&lookup, 5),
                    kept.rank(&lookup, 5),
                    "{attribute} at {n}"
                );
                assert_eq!(
                    whole.scored(&lookup),
                    kept.scored(&lookup),
                    "{attribute} at {n}"
                );
                assert_eq!(
                    format!("{:?}", whole.keyed_values(&lookup)),
                    format!("{:?}", kept.keyed_values(&lookup))
                );
                assert_eq!(whole.catches(&lookup), kept.catches(&lookup));
            }
            assert!(
                kept.schemas[schema.name()].values.len()
                    < whole.schemas[schema.name()].values.len()
            );
        }
    }
}
