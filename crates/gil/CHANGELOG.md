# Changelog — Gil (Rust crate and Python package `iyulab-gil`)

The Rust crate (crates.io) and the Python package (PyPI), both published as `iyulab-gil`, share this version line.
Versions follow `0.x`: a minor release may change the public API, and each such change is listed under **Breaking**
with what to do. The .NET library on NuGet (`Gil`) keeps its own line in the repository's root `CHANGELOG.md`.

## Unreleased

### Added

- **A Python wheel for Windows on Arm** (`win_arm64`), beside the x64 one. Installing there no longer needs a Rust toolchain.

### Documentation

- `docs/measurements.md` names the data behind every measurement and says which can be run again. Measurements made on
  aircraft maintenance reports are withdrawn: `ThresholdRule::Pooled` is described on seven replays in place of eight, and
  its share of answers by sender on three collections in place of four.

## 0.19.0

### Breaking

- `replay::ThresholdChoice` gains `optimism`, `KeyFieldsTrial` and `KeyFieldsChoice` gain `catching`, and `LayerOptions`
  gains `key_optimism`. **To migrate**: end a `LayerOptions` literal with `..Default::default()`; set `optimism: 0.0` and
  `catching: None` where you build the others yourself. Saved replays read as before.

### Added

- **How the last answers came back, value by settled value** (experimental). A promise is an average over an
  attribute's values, so the records settled as one of them, a value just come into use most of all, can be answered
  wrongly nearly every time while the average holds. `keeper::realized_values` (Python: `realized_values`; C ABI: `gil_realized_values`)
  gives, for each settled value, how many of its last 30 judged answers were right, the answer most often given in its
  place, and how many records were settled before and since it was first used. An answer whose record does not say how it was
  settled is counted as unjudged. It moves no threshold and raises no stale reason.

### Changed

- **A promise allows for the threshold having been picked on the answers it is measured on.** An attribute answered on a few
  records in a hundred promised several points more than its next answers kept, however long the history. The choice is
  now made again along the history, and what its promises turned out too high by comes off
  (`ThresholdChoice::optimism`; Python: `optimism`). Thresholds and answers are the same; promises are the same or lower, next to nothing for an
  attribute answered often. In 28 samples of about 700 records from each of five public collections, the three attributes
  that had promised too much went from 4.2 points above what their answers kept to 1.7 below; the promises of the other
  25 came down by 0.4 points on average, and by 3.4 at most. Pass `LayerOptions::key_optimism` (Python: `key_optimism=`) so that the layers' promise
  counts the picking of the key attributes as well.

### Fixed

- **Choosing key attributes no longer trades away values to catch.** With `must_catch` set, `select_key_fields` counted a record held
  back only as an answer lost, so a set of keys that missed more of those values could win. Such a set is now never chosen.
  Fewer keys still hold fewer records back where that misses nothing more in the replay; `catching` now says how many such records
  were answered, and how many values were missed.

### Documentation

- The READMEs say what a promise is about: agreement with whoever settles the records. Where a model settles them it is
  agreement with that model, not correctness.
- The README said answers stay right where new values keep coming. That holds for the average, not for the records whose
  right value is new; it now says so, and what to do while one set of values gives way to another.

## 0.18.0

### Breaking

- **`tuning::AttributeTuning` gains `settled`, and `tuning::Stale` a reason, `AttributeSettled`** (see Added). **To
  migrate**: end an `AttributeTuning` literal with `..Default::default()`, and where you match every reason treat the new
  one as `Settled` — choose again.
- **The C ABI is version 10.** `gil_tuning_capture` and `gil_tuning_stale` take `settled` as JSON,
  `{"records": n, "attributes": {"<attribute>": n}}` (`attributes` may be left out), in place of a number;
  `gil_settled_count` gives it.

### Added

- **A judge outside Gil may answer a record held back by a value to catch** (experimental). Once a value in `must_catch`
  was settled under a record's key no memory answers it, and no judge was asked either, though only the record's content
  can tell a mixed key's values apart. With `Attribute::ask_when_caught` (off by default) such an answer carries
  `needs_external`, and a trusted judgement answers it. `replay::select_held_threshold` chooses the threshold to trust it
  at from its decisions on held records alone (`JudgedDecision`): the target precision, and a ceiling on the share of the
  values to catch that it gave another value. `replay::held_decisions` reads those decisions from settled records.
  `Answer::caught` says, with or without the option, that a value to catch held the record back. Python:
  `select_held_threshold`, `held_decisions`, `answer["caught"]`.
- **A tuning is stale when one attribute's own settlements moved by a tenth.** Only the number of records was compared,
  so when an attribute's values were handed over again as `Fill` because its meaning changed, or the attribute passed
  from people to an import, its thresholds stood on settlements no longer counted while the records stayed as many.
  `tuning::Settled::count(&schema, &records, &choice)` counts the records and each attribute's settlements as the
  replays do; `Tuning::capture` and `Tuning::stale` take it, `AttributeTuning::settled` keeps the attribute's count, and
  the reason is `Stale::AttributeSettled { attribute, chosen, now }`. An attribute with fewer settlements than
  `minimum_answered`, at the choice and now, is not judged: no threshold could rest on them. A `Keeper` counts them
  itself, so one with sparsely settled attributes chooses again more often than before. A number of records
  still goes in place of the counts, and then — as for a tuning written before this — no attribute is judged apart.
  Python: `count_settled`, and `capture_tuning` and `tuning_stale` take it or the number.

### Notes for a host that may roll back

- **JSON written with what a version adds does not read in the version before.** A tuning that holds an attribute's
  `settled` is refused by 0.17.0 and before as an unknown field; captured with a number of records alone it has none and
  reads there. Likewise (since 0.17.0) a settled record whose settlement is `Picked` is refused by 0.16.0 and before as an
  unknown kind, while records without one read in both directions. A schema that sets `ask_when_caught` is refused too.
  Before rolling back, drop the tuning and choose again, and take those records out or write their kind anew.

## 0.17.0

### Breaking

- **`schema::SettlementKind` is `#[non_exhaustive]` and has a new kind, `Picked`.** A `match` on it outside the crate
  needs a wildcard arm. **To migrate**: add `_ => …` where you match every kind.
- **`decider::Evidence::Key` is a struct variant, `Key { key, record }`, and `key_memory::Candidate` gains `record` and
  is `#[non_exhaustive]`** (see Added). The JSON of the evidence only gains `record` beside `attribute` and `value`.
  **To migrate**: `Evidence::Key { key, .. }` in place of `Evidence::Key(key)`; build it with `record: None`.

### Added

- **`SettlementKind::Picked` (`Settlement::picked`): a decision picked by a rule, settled without the answer in view.**
  A decision sent to a person because it looked doubtful is not a check — it has no draw probability — and settled as
  `Enter` it leaned the promise toward the doubtful ones. `Picked` is learned by memory and never counted by choosing
  thresholds or by the realized precision, whatever `counting` says. `usage::usage` reports such settlements apart:
  `AttributeUsage::picked`, and, against the answer the record keeps, `picked_judged` and `picked_right` (Python: the
  same keys; `OpenRecord.settle` takes `"Picked"`).
- **The record behind a key-layer candidate.** `Evidence::Key { record }` (and `key_memory::Candidate::record`) names the
  settled record that settled the value under the backing key last — by settlement time, then record id; never the
  record asked about again, never a value the application filled — so a host can read what else that record settled.
  Python: `"record"` in the key evidence.

## 0.16.0

### Breaking

- **The experimental similar candidates are removed.** `schema::Attribute::similar_candidates` and
  `similar_vote::ranking` are gone, and a schema JSON that sets `similar_candidates` (Rust with `serde`, Python, the C ABI)
  is refused as an unknown field. It had no user in the versions that carried it. The value the similar record layer votes
  for, its score and its trust are unchanged; a schema that never set it and every stored tuning read as before. **To
  migrate**: remove the setting, also from any stored schema that holds it; the answer's candidates then end with the
  usual ones.

- **`usage::usage` takes the schema the records were settled on.** It needs to know which class a value is of (see
  Fixed). Python's `gil.usage` and the C ABI's `gil_usage` take it too, first; the C ABI is version 9. **To migrate**:
  `usage(&schema, &records)` in place of `usage(&records)`, in Python `gil.usage(schema, records)`; for records settled
  on several editions of a form, count each edition's with its own schema.

### Added

- **Experimental: the realized-precision watch without a keeper.** `keeper::stale_realized` says whether one attribute's answers stopped
  keeping the promise from settled records and the target alone, by the rule a keeper told to watch uses. It is for an
  application that chooses its thresholds with the selection functions and holds no `Keeper`. Python:
  `gil.stale_realized`; C ABI: `gil_stale_realized`.

### Fixed

- **The realized-precision watch reads the answers settled last, not the ones handed over last.** A `Keeper` takes records
  in any order, but `Keep::watch_realized` judged the last 100 answers in the order they came in, so a host that loads its
  records in another order than they were settled in could have an older hundred judged. They are now taken by
  `settled_at`, as the replays take them. A host whose records come in as they are settled sees no change.
- **A check of a coarse level's answer is right when the value settled is of the class.** Such a check keeps the class as
  the answer it is judged against, and the class was compared with the settled value itself, so every one counted as
  wrong: `realized()` and `first_checks_right` read too low for an attribute whose class answers were checked, and
  the realized-precision watch could speak though the classes were right. An attribute with no coarse level counts as
  before. Counts already made from such checks are wrong; count the records again.

### Documentation

- The Python README says how far a replay's answers came toward `minimum_answered` (the `reach` key of a layer's
  result), and its selection example prints it.
- The text on the realized-precision watch says that three of the thirteen public streams with no revision say little
  about false alarms: one gave it no answers and two fewer than 1,000.

## 0.15.0

### Breaking

- **The experimental thresholds for the first record of a batch are removed.** `keeper::Keep::first_of_batch`,
  `keeper::Keeper::chosen_first_of_batch`, `schema::Attribute::first_of_batch`, `schema::FirstOfBatch`,
  `schema::Schema::with_first_of_batch`, `for_first_of_batch` and `has_first_of_batch`, `decider::Decider::is_first_of_batch`
  and `schema_for`, `open_record::OpenRecord::is_first_of_batch`, `tuning::Tuning::promise_first_of_batch` and
  `first_of_batch_promise_of` and the six `tuning::AttributeTuning` settings for first records are gone, and so are
  Python's `first_of_batch=` of `Keeper`, `Schema.with_first_of_batch` and `for_first_of_batch`, `Decider.is_first_of_batch`,
  `OpenRecord.is_first_of_batch`, `record_first_of_batch_promise`, `first_of_batch_promise_of` and the `first_of_batch`
  key of a keeper's choice, and the C entries `gil_open_record_is_first_of_batch`, `gil_decider_is_first_of_batch`,
  `gil_schema_with_first_of_batch`, `gil_schema_for_first_of_batch` and `gil_tuning_promise_first_of_batch`; the options
  JSON `"first_of_batch"` is refused as an unknown field. It had no user in the versions that carried it. **Stored
  data**: a schema or a tuning the versions that carried it wrote names `first_of_batch` (and a tuning the five
  first-record settings) with nothing set; that still reads, as left out. One that holds thresholds for first records is
  refused, saying so. `OpenRecord::with_batch` stays: the batch goes on the saved record. **To migrate**: choose and
  promise the first records apart yourself, with `usage` over their records.
- **The experimental restart on a new edition is removed.** `keeper::Keep::restart_on_form_version` and
  `keeper::Keeper::form_version` are gone, and so are Python's `restart_on_form_version=` of `Keeper`,
  `Keeper.form_version` and the `form_version` key of its choice; the options JSON `"restart_on_form_version"` is
  refused as an unknown field. It had no user in the versions that carried it. `Record::form_version` stays: it is still
  read and written as a record's edition. Thresholds, promises and a tuning's fingerprints are unchanged. **To
  migrate**: where a revision changes what the codes mean, make a new keeper and decider from the records of the new
  edition yourself — split the records by `Record::form_version`.
- **The experimental similar elements are removed.** `schema::Attribute::similar_elements`,
  `keeper::Keeper::similar_elements`, `keeper::ElementAnswer`, `decider::Decider::similar_elements`,
  `decider::ElementShare`, `replay::select_similar_elements`, `similar_vote::element_shares`, `elements_of`,
  `join_elements` and `ELEMENT_SEPARATOR` are gone, and so are Python's `Keeper.similar_elements` and
  `gil.ElementAnswer` and the C entry `gil_keeper_similar_elements`; a schema JSON that sets `similar_elements` is refused
  as an unknown field. It had no user in the versions that carried it. An attribute that takes several values takes no
  `memory_threshold`, as before the setting existed; a schema that never set it, its tuning's fingerprints and every
  stored tuning read as before. **To migrate**: build the bindings and the native library together; where you wanted
  element-by-element answers, rank the values yourself from the records the similar record layer would have voted on.
- **The experimental value-tails report is removed.** `replay::LayerOptions::value_tails`, `keeper::Keep::value_tails`,
  `replay::LayerThresholds::value_tails`, `replay::ValueTail` and `replay::VALUE_TAIL_DECISIONS` are gone, and so are
  Python's `value_tails=` of `select_layers` and `Keeper`, the `value_tails` key of its results and `gil.ValueTail`; the
  options JSON `"value_tails"` is refused as an unknown field. It had no user in the versions that carried it.
  Thresholds, promises and a tuning's fingerprints are unchanged. **To migrate**: where you wanted the per-value report,
  count, per settled value, how many of the latest decisions the thresholds answered with another value yourself from
  the decision records (`select_layers` hands them out).
- **The experimental unseen-mass estimate is removed, and the C ABI is version 8.** `keeper::Keeper::unseen_mass`,
  `keeper::UnseenMass`, Python's `Keeper.unseen_mass` and the C entry `gil_keeper_unseen_mass` are gone. It had no user in
  the versions that carried it. A binding built for ABI 7 is refused by a library of ABI 8 at its first call. **To
  migrate**: build the bindings and the native library together; where you wanted the estimate, count the values settled
  on exactly one record over the records that settled one yourself.
- **The experimental least-cost rule is removed.** `replay::ThresholdRule::LeastCost`, `replay::Calibration`,
  `replay::CalibrationStep`, `LayerThresholds::calibration` and `schema::Attribute::calibration` are gone, and so are
  Python's `rule=\"least_cost\"`, `gil.Calibration` and `gil.CalibrationStep`; a schema JSON with a `calibration` is refused as
  an unknown field, and a `LayerThresholds` struct literal that names `calibration` no longer compiles. It had no user in
  the versions that carried it. `EveryBand` and `Pooled` are unchanged, and so are a tuning's fingerprints. **To
  migrate**: choose by `EveryBand` or `Pooled`; where you read the target as a cost, set it to `1 − 1/ρ` for yourself.
- **The experimental key-combination setting is removed.** `schema::Attribute::key_combine` and `schema::KeyCombine` are
  gone, and a schema JSON that sets `"key_combine"` (Python: the attribute dict key) is refused as an unknown field. It
  had no user in the versions that carried it. The default, adding the strengths up, is unchanged: scores, thresholds, a
  tuning's fingerprints and every stored tuning read as before. **To migrate**: leave an attribute that repeats another
  out of `key_fields` instead of setting `KeyCombine::Max`.

### Added

- **`replay::Reach` and `ThresholdReplay::reach`** — what every answer a replay found is worth, taken together
  (`answered_weight` and `effective_answered`, `answered_weight² ÷ Σ weight²`), which is the amount
  `Choice::minimum_answered` is judged against. It is reported whether or not a threshold was chosen, so a host can say
  "n of the minimum" without counting weights itself; `candidates` stays the raw count, which differs from it once checked
  values weigh more than one. `None` when no lookup found a candidate, and `serde(default)` for a replay saved before
  the field existed. `ThresholdReplay` is `non_exhaustive`, so the field is not breaking. Python's `ThresholdReplay` has
  `reach` and `Reach`, `Gil.ThresholdReplay` has `Reach`.

## 0.14.0

### Breaking

- **`replay::ThresholdReplay`, `tuning::Tuning` and `usage::AttributeUsage` are `#[non_exhaustive]`.** They are what the
  crate returns, and a field added to one broke every struct literal of it outside the crate in the version that added it.
  A value the crate returns reads as before, and so does a field assignment on it; what no longer
  compiles outside the crate is a struct literal, with or without `..`, and a pattern that lists every field without
  `..`. Their `serde` form is unchanged. `tuning::Stale` stays exhaustive: a new reason should fail a `match` rather than
  fall into a `_` arm. **To migrate**: take a value from the function that makes it (`Tuning::capture`, a replay, `usage`)
  and assign the fields you need; add `..` to a pattern. A field added to these three later is not a breaking change.
- **A tuning's fingerprints, `schema` and `choice`, are 16 hexadecimal digits of text in JSON.** They were JSON numbers: 64-bit
  values above 2^53, which a JSON reader that holds numbers as doubles (a JavaScript `JSON.parse`) rounds — a tuning that
  went through one no longer matched its schema, so `tuning_stale_carried` said `"schema"` for a tuning that had not
  changed. The fields stay `u64` in Rust and `ulong` in .NET; only the `serde` form changed, and a tuning written with
  numbers (including `0` for a tuning that recorded no choice) still reads. A version before this one does not read the new
  form. Python: `tuning["schema"]` and `tuning["choice"]` are `str`. **To migrate**: keep and pass the two on whole and
  compare them for equality only; replace a comparison against an integer. A tuning already stored needs no rewrite.
- **`Tuning::capture` and `Tuning::stale` take the choice they were asked with, and `Tuning` records it.**
  `Tuning::capture(schema, settled, &choice, rule)` replaces the target-precision argument and
  `Tuning::stale(schema, settled, &choice, rule)` receives the settings the next choice would be asked with: the target,
  the fewest answers, the kinds counted, the batches left out, and the rule. `Tuning` has a new field, `choice`
  ([`tuning::choice_fingerprint`], 0 when a tuning written before it is read), `tuning::Stale` a new variant, `Choice`
  (the order of the reasons is version, schema, choice, settled records), and `Keep::choice` is public. A changed minimum,
  counting or rule used to leave the stored thresholds standing; only the target could be compared, by the host.
  `Tuning::stale_carried` does not read it. The C ABI `gil_tuning_capture` and `gil_tuning_stale` take an options text
  (as `gil_select_layers` reads it) in place of the target (still version 7). Python: `capture_tuning` and `tuning_stale`
  take `minimum_answered`, `counting`, `rule` and `uncounted_batches` beside the target (`tuning_stale` requires the
  target; it returns `"choice"` for the new reason). **To migrate**: pass the choice you chose with (`Keep::choice()`
  and `Keep::rule` for a `Keep`), add `choice: tuning::choice_fingerprint(&choice, rule)` to a `Tuning` literal and an
  arm for `Stale::Choice`, and choose again when it says so.
- **Python: `Answer["source"]` is `None` when no layer had a candidate.** It was the string `"None"` (the core's name for
  "no layer"), which is true in `if answer["source"]:`. The type is `str | None`, and `promise_of`,
  `first_of_batch_promise_of` and `coarse_promise_of` take `None`. **To migrate**: compare with `None` instead of
  `"None"`. The core's JSON, the C ABI and .NET (`Source.None`) are unchanged.
- **`Decider::offer_external` refuses a blank value.** A ranked value that is empty or white space panics (a contract
  violation: `ValueError` in Python, `GIL_PANIC` in the C ABI) with `an external judgement offered a blank value for '<attribute>'`;
  it was kept as an answer for an attribute with no declared values. **To migrate**: leave a blank out of the ranked values.
- **`schema::InView` and `schema::Record` have a new field, and `usage::AttributeUsage` four.** `InView::carried`,
  `Record::promises_carried` and `AttributeUsage::{carried_promised, carried_promise_sum, carried_right_weight,
  carried_judged_weight}` break a struct literal of those types; values the crate returns are unaffected, and an old
  record line reads back unchanged. A line that carries `promises_carried` is refused by versions before this one.
  **To migrate**: add `carried: false` to an `InView` literal and `..Default::default()` (or the new fields) elsewhere.
  `gil_open_record_settle` (C ABI 7) takes one more argument, `in_view_carried` (0 for none).
- **`tuning::Tuning` has a new field, `scale`, and `tuning::Stale` a new variant, `Scale`.** A struct literal of
  `Tuning` no longer compiles without the field, and an exhaustive `match` on `Stale` needs the arm; tunings the crate
  returns, and a tuning written before the field existed (it reads back with `scale` 0), are unaffected. **To migrate**:
  add `scale: gil::tuning::SCALE` to a literal and an arm for `Stale::Scale { chosen, now }`. The C ABI version is now 7
  (a new function; no existing one changed), so a binding and its native library must be built together.
- **A decided attribute settled as a blank is refused.** `Schema::check_record` — which `KeyMemory::put`,
  `OpenRecord::reopen` and the Python and C ABI record reads now call in place of `check_placement` — refuses a record
  whose decided value is empty or white space, or whose set holds such an element: `record '<id>': '<attribute>' is
  settled as an empty text; leave it out of values (and settlements) when nothing was settled`. `OpenRecord::check_settle`
  refuses a blank settlement the same way. A blank cell read as a value was learned as one more value and, with enough
  of them, kept every threshold from being chosen with nothing to say why. **To migrate**: leave the attribute out of
  `values` and `settlements` for a record that settled nothing. `check_placement`, which serves the questions a host asks
  mid-form, and observed attributes are unchanged.
- **`replay::ThresholdReplay` has a new field, `absence`.** A struct literal of it no longer compiles without the field;
  replays the crate returns are unaffected. **To migrate**: add `absence: None`, or build the replay from what a
  selection returned (`..replay`).

### Added

- **A promise measured on records kept in another store is kept apart and counted apart.** Mark the settlement
  (`Settlement::with_carried_promise`; `promise_carried` in Python; `promiseCarried` in .NET) when the promise in view
  came from a tuning carried from elsewhere (`Tuning::stale_carried`): the record keeps the attribute in
  `Record::promises_carried` — refused with no promise to carry — and `usage` counts those answers again apart
  (`carried_promised`, `carried_promise_sum`, `carried_right_weight`, `carried_judged_weight`, with `carried_promise()`
  and `carried_realized()`), so whether the promises measured on this store's own records held can be told from whether a
  sample shipped with a form did: its own are the whole less the carried.
- **A tuning chosen on records kept elsewhere can outlive a release: `Tuning::stale_carried` and the score scale.**
  `Tuning::stale` says a tuning is stale whenever the crate version or the count of settled records moved — right for a
  tuning a host chose on its own records and can choose again, wrong for thresholds measured on records kept in another
  store (a sample shipped with a form), which cannot be chosen again where they are used. `Tuning::stale_carried(schema)`
  asks only what decides whether such a threshold still means anything: the **score scale** (`tuning::SCALE`, recorded
  as `Tuning::scale`) and the settings the choice rests on. `SCALE` is raised only by a release that changes how a score
  is computed or the range scores live in; a golden test (`tests/scale.rs`) fails when the golden scores change while it
  does not, so a release that leaves every score as it was keeps every carried threshold valid. Available as
  `gil_tuning_stale_carried` (C ABI), `tuning_stale_carried` (Python) and `Tuning.StaleCarried` (.NET).
- **A replay that chose no threshold says why.** `ThresholdReplay::absence` is `Some(`[`Absence`]`)` when `chosen` is
  `None` — `NothingToReplay` (no lookup reached the layer), `NoCandidate` (none found a candidate at any score),
  `TooFewAnswers` (answers worth fewer than `minimum_answered`, even at the lowest score) or `TargetNotMet` (answers
  enough, but no threshold met what the rule asks) — and `None` when a threshold was chosen. A layer with no threshold
  gives no answer, so this is also why it abstains. Choices are unchanged. It is in the replay's `serde` form as
  `"absence"` (the variant's name, or `null`; a replay saved without it reads as `None`), so the C ABI, the .NET binding
  and the Python binding carry it: Python `select_layers(…)["key"]["absence"]`.

### Fixed

- **A tuning chosen under one `key_combine` no longer stands under another.** The schema fingerprint behind
  `Tuning::stale` left out how the keys' strengths combine (`KeyCombine`), which changes every key score. It is written
  into the fingerprint only when it is not the default, so a tuning stored before stays valid. The settings the choice
  was asked with (target precision, fewest answers, which settlements count, which batches are left out) are still not
  compared by `stale`, which does not receive them — its documentation now says so and what a host that stores a tuning
  does instead.

- **`usage` counts a first check that kept the answer but not its layer as answered.** A first check whose record
  kept the answer (`suggested`) and not the layer (`sources`) was counted as a decision the decider abstained on: it
  was left out of `answered`, `first_checks` and the precision the checks give, and out of `first_checks_without_answer`
  too, since an answer was kept. An audit of the same record, a threshold replay and a keeper's watch all judge a check
  against `suggested` alone; now `usage` does as well, so such a decision is answered and is a first check, and
  `first_checks_without_answer` counts only the first checks that kept no answer. Records that keep the layer are counted
  as before.

### Changed

- **A `settled_at` that cannot be read says what it takes.** `null`, a boolean, a fraction or a list gave the serde phrase
  `data did not match any variant of untagged enum Time`; it now says it expected ticks (an integer) or a time
  `yyyy-MM-ddTHH:mm:ss`, with an optional fraction and `Z` or an offset, as a text that is not a time already did.

- **A record line is read as RFC 3339, and one that does not read is named by its record.** `settled_at` as text takes
  the fraction in one to seven digits or none, and `Z` for UTC, so `datetime.isoformat()` and most other tools' output
  read as they are (the seven-digit form still does; an offset past ±14:00 and more than seven digits are refused). The
  Python `OpenRecord` reads the same forms. A record line that does not read — in the C ABI's `gil_records_new` and
  `gil_open_record_reopen`, and the Python binding's `records` — now says `record 'id': <reason>` instead of a position
  inside the line's own JSON (`… at line 1 column 49`), which named nothing the host wrote.

- **`usage` reads the promise display only where the answer had a promise, and a time text's offset stops at ±14:00.**
  The documentation said both; the code read `promise_shown` beside an answer that kept no promise (counting it as a
  hidden promise) and accepted offsets up to `+14:59` / `-14:59`. Records that keep a promise wherever they
  keep a display, and offsets a zone has, are counted and read as before; a line that carried a display with no
  promise no longer enters the display counts, and an offset past ±14:00 is refused like any time out of range.

- **Settling the latest record again no longer refolds its key counts.** Settling a record again, or removing it,
  took its earlier settlement away and had the next lookup fold every settlement under the key afresh — a cost that grew
  with the records (about 12, 49 and 309 µs a re-settle and lookup at 25,000, 100,000 and 300,000 records on one key).
  When the settlement taken away is the latest under the key, as when a record just settled is corrected, the counts
  now go back to what they were before it, to the bit, and the cost stays flat (about 2 µs). Answers are the same to
  the bit; taking away an earlier settlement folds afresh as before.
- **A keeper keeps less of each record.** `Keeper`'s own copy of the settled records now holds what its replays and its
  realized-precision watch read, and leaves out what only the caller's own counts read — `sources`, `promises`,
  `scores`, `settle_ms`, `open_ms`, `settled_by` and `promise_shown`. Choices and staleness are the same; for records
  that carry all of those on three decided attributes, the memory a keeper takes on when it settles them falls by about
  a fifth (16 → 12.7 KB a record at 100,000 records, measured through Python). Records that carry none of them are
  unchanged.

### Documentation

- **The promise's window says what it counts.** The latest `RECENT_RECORDS` records a promise is taken over are the
  stream's last places in settlement order: a value the application filled and a record that does not name the attribute
  each take one, so an attribute settled on only some records is judged on fewer answers and its promise's interval is
  wider for it. The `RECENT_RECORDS` docs say so; the window itself is unchanged.

- **Deleting a record is the host's job in its store too.** `Keeper::remove` takes a record out of the decider and the
  replay, but the line format has no tombstone: a line left in the host's store is read, and learned, again at the next
  start. The `Keeper::remove` docs and `docs/settled-records.md` say so. The Python package now lists Python 3.12 among
  its classifiers (the tests run on it; the wheel is `abi3` for 3.11 and later).

- **The judge-threshold documentation says what a running system's own records cannot show.** A record keeps the
  judge's score only for an answer that was shown, and an answer is shown only at or above the threshold in use, so a
  threshold chosen from those records can stay or rise but never find that a lower one would also hold the target. The
  Rust docs of `replay::scored_decisions` and `Record::scores`, `docs/settled-records.md` and the crate and Python
  READMEs now say so, and what to do about it: keep the judge's candidate and score on a sample of the cases it gave
  below the threshold too, settled by a person who saw it or drawn as checks with their probability.

- **`Keeper` is `Sync`, and the build keeps it so.** Its documentation said "not thread-safe"; a shared reference only reads, so
  readers may share a keeper while nothing changes it, and a change takes exclusive access. The C ABI header says the same
  for `GilKeeper`, and both are now checked at compile time.

- **`Answer::candidates` is documented as ordered by layer, not by score.** The docs said "best first", which reads as a
  score order. The order is the layers' priority — the values the key and similar-record layers trust, then what an
  external judgement offered, then the values they do not trust — and a score is on its own layer's scale, so scores of
  different candidates are not comparable. `answered` says whether the first candidate is trusted; when it is not, that
  candidate is a layer's fallback value, not a suggestion. The Rust, Python and C ABI docs say so; behavior is unchanged.

## 0.13.1

A patch on 0.13.0: two Python input fixes and the documentation a first user follows. The core, the C ABI and the .NET
library are unchanged.

### Fixed

- **Python: `OpenRecord` and `settle` read a record line's time text and a `datetime` with a zone.** The documentation
  said a time is ticks or the time text of a record line, but only ticks were read: a text, a `float` or a `datetime`
  raised `TypeError`. `settled_at` and `now` now take ticks as before, the line's `yyyy-MM-ddTHH:mm:ss.fffffff±HH:MM`
  text, or a `datetime` that has a time zone; a `datetime` without one names no instant and is refused.
- **Python: `select_score_threshold` refuses a scored decision that leaves out `right`.** Such a decision was counted
  as wrong without a word, so a mistake in the input read as a precision of 0.0 and a threshold that could not be set.
  It now raises `ValueError` naming the decision. **To migrate**: say whether the judge's best value was the settled one
  (`right: True` or `False`) on every decision that has a `score`; a call that gives `right` is unchanged.

### Documentation

- **The Python README's samples run as written**, in the order a reader meets them, and a script
  (`scripts/check-readme-samples.py`) keeps it so. The README opens with a first run from a table to `usage`, and says
  what a promise is counted over and where `promise_of` applies.
- **The Rust crate's README is its documentation** (docs.rs opens on it) and starts with a quick start that runs as a
  doc-test. The Rust examples of the three crates' READMEs compile as pasted, which `scripts/check-readme-rust.py`
  checks in a fresh project.

## 0.13.0

### Added

- **`usage` tells a hidden first settlement from a later audit, and counts the answers by whether their promise was
  displayed.** `AttributeUsage::first_checks` and `first_checks_right` count, once each and unweighted, the checks that
  were a decision's first settlement — the answer kept from view when it was first settled — read as
  `first_checks_realized()`. `audits` counts the checks that came after the first settlement of the same id (an audit of
  the settler), and `first_checks_without_answer` the first checks whose record kept no answer, which should stay 0.
  `promise_display` counts the answers accepted or corrected by their `promise_shown` draw, one `PromiseDisplay` per
  draw probability, lowest first. A decision's first settlement is the earliest `settled_at` among the given records of
  its id (the earlier given on a tie), so a host that counts by period passes the records of the decisions first
  settled in it, their later audits included. Python's `usage` returns the same keys (`PromiseDisplay` is its typed
  entry) and the C ABI's `gil_usage` the same JSON.

### Changed

- **An audit is no longer counted as another decision.** A check of a decision already settled — the same id settled
  again, later — was counted by `usage` as one more decision, which raised `decisions` and, when the audit kept no
  answer, `abstained()`, and lowered `answer_rate()`. It is now counted in `audits` instead, and still judged against
  the answer it keeps like any check (`checked`, `realized()`) — as the threshold replays and a keeper's
  realized-precision watch judge it. Hosts that record no audits see the same counts.

### Breaking

- `AttributeUsage` has five more public fields; a struct literal that names every field adds them or ends with
  `..AttributeUsage::default()`.

## 0.12.1

### Fixed

- **A record line whose check probability no draw can have is refused.** `probabilities` holds, for an attribute
  settled as a check, the probability it was drawn with — above 0 and at most 1, as `Settlement::check` already asked.
  A line read with 0, a negative number or one above 1 was taken as given, and the places that read it disagreed:
  choosing thresholds counted such a check as one ÷ the number (infinitely many decisions at 0, fewer than none below
  it), while `usage` and a keeper's realized-precision watch skipped only 0 and below. Reading the line now refuses it
  with a message naming the attribute, and every reader counts a check by the same rule — a record built in code with
  such a probability has that check counted as nothing. Python reads it in a record dictionary and the C ABI in a
  record's JSON, with the same refusal.

### Changed

- **A keeper with several decided attributes takes far less memory.** Each of its replays asks about one attribute, yet
  kept the key memory of every decided attribute — the same tallies once per attribute, and again in each checkpoint.
  A replay now keeps only its own attribute's: on a synthetic stream of 100,000 short records with three decided
  attributes, what choosing thresholds adds went from about 23.5 KB to 12.9 KB a record, and a keeper with its decider
  from about 38 KB to 28 KB. Thresholds, promises and decision records are the same to the bit; a keeper with one
  decided attribute, and the decider, are unchanged.

## 0.12.0

### Added

- **A record says whether a promise was displayed beside its answer.** `Record::promise_shown` (`promise_shown` in a
  record line) holds, for each decided attribute settled with an answer and its promise, whether the promise was
  displayed and the probability it was drawn to be displayed with — fixed before the draw, 1 for a host that always
  displays it and 0 for one that never does. A host that displays the promise on a random share of decisions can then
  see whether displaying it changes what people settle. The host writes it on the record it saves, as it writes
  `settle_ms`; a reopened record keeps it until the attribute is settled again. A promise displayed at probability 0,
  or not displayed at 1, is refused when the record is read. Python reads it as the `promise_shown` entry of a record
  dictionary; the C ABI reads it in a record's JSON. Versions up to 0.11.0 refuse a line that carries it, so write it
  for a reader of this version or later.

### Documentation

- **The settled-record format says what a check carries.** `suggested`, `sources` and `promises` were described as what
  was in view when an attribute was settled, which reads as empty for a `Check` — a value settled by someone who did not
  see the answer. A check is judged against the answer kept from view (`usage` counts it right when the value settled
  equals `suggested`), so a host records that answer, its layer and its promise on the check as on any other answer.
  `docs/settled-records.md` and the `Record` field docs now say so.

- **The Python README names the score its embedding comparison used.** The judge that answered about 1.2 times as many
  cases as the similar record layer scored each answer by the similarity-weighted share of the value among its ten
  nearest settled cases; the README called this a nearest-neighbour score, which reads as the cosine of the nearest
  case. Scored that way instead, with the same model and the same answers, the judge answered only about two thirds as
  many as the similar record layer, at about the same precision. The paragraph now says which score was used and that
  the score matters as much as the model.

- **The Python README says what unanswered attributes go on to show.** On public vulnerability records and public bug
  reports replayed through the keeper at a target of 0.9, a value it abstained on was later corrected 3.51 and 1.70
  times as often as one it answered (the bug-report ratio holds once one component filled by a single account is set
  aside; kept, it is 0.22). The paragraph states the limits — a relative risk on two derived public streams, not a
  review order — and links the replication kit, which rebuilds the first ratio exactly and the second
  approximately (the bug histories keep changing).

## 0.11.0

### Added

- **Experimental: `Attribute::similar_candidates`, the similar record layer's runners-up as candidates.** A decided
  attribute with a single value may set it (0, the default, is off). With more than one, the values that drew less of
  the vote follow the value the layer voted for in `Answer::candidates`, in the order `similar_vote::decide` ranks them,
  each scored by its share of the vote (`similar_vote::ranking`), never trusted. The first candidate, its score and its
  trust are as without; the runners-up come besides the answer's usual candidates, not counted against their cap; the thresholds `Keeper` chooses and the
  tuning fingerprint do not depend on it. A schema that leaves it off serializes as before. The C ABI and Python read it
  from the schema's JSON.

- **Experimental: `Choice::uncounted_batches` and `Keep::uncounted_batches`, history taken into memory without being counted.**
  Records from the named batches (`Record::batch`) are replayed into memory like any other settlement but not asked
  about, so no threshold or promise rests on them. It is for history loaded in bulk from another system, whose records
  carry no settlement order worth testing: the memory learns from them, and the thresholds are chosen on the records
  settled since. It is the source of a record, not how it was settled, so `counting` is untouched and records from other
  batches settled the same way still count (borrowing a settlement kind that `counting` leaves out did both at once).
  Empty, the default, counts every batch. The C ABI reads it as the selection options' `uncounted_batches`, and Python as
  the `uncounted_batches` argument of `select_layers`, `select_key_fields`, `select_coarse` and `Keeper`.
  A `Keeper` leaves them out of what it watches too: `Keeper::stale` goes stale on a tenth more or fewer records it
  counts (`Keeper::counted`; `Tuning::settled` is that number), not on a tenth of everything settled, so a large
  import does not hold the first choice's staleness off until a tenth of the import has been settled since; and
  `watch_realized` judges only the answers of counted records. `Keeper::settled` still counts every record.

- **Python: `gil.__version__`**, the version of the installed package, and the PyPI classifiers name Python 3.11 and CPython
  (the README states the lower bound).

### Breaking

- **`replay::Choice` has a new field, `uncounted_batches`, and so has `keeper::Keep`.** Where you build either with a struct
  literal, add `uncounted_batches: &[]` to a `Choice` and `uncounted_batches: Vec::new()` to a `Keep` (or build a `Keep`
  with `..Keep::new(target)`). Nothing else changes while it is empty.

### Changed

- **A record settled out of order, or taken out, no longer has the keeper replay everything.** `Keeper` keeps checkpoints
  of its replays from the first such record on (the newest two and the last of each doubling of records gone through,
  two to three times the memory of the replays themselves, measured on a synthetic stream; a keeper whose records come in order keeps none), and the next
  `rechoose` goes on from the last checkpoint before the record. The first out-of-order record still replays from the
  start, leaving the checkpoints on its way. The thresholds and promises are the same as a replay from the start
  chooses; the public surface is unchanged. `rechoose_with` hands its sink only the records it goes through this time,
  which after such a record are those from the checkpoint on.

- **Replays go through the records in place instead of copying all of them first.** `select_layers`, `select_coarse`,
  `Keeper::rechoose` and the other replays used to hold a second copy of every record while they ran; they now hold a
  reference to each, and copy only a record the application filled a value of (without that value). The choices are the
  same to the bit. On a synthetic stream of short records the process held about 1.5 KB a record less after a choice,
  about a fifth of what it held.

- **`LexicalMemory` takes about a third less memory** (so does the checkpoint of a keeper, which copies it): a remembered
  text no longer keeps its weights, which only its norm was ever read from, and its n-gram ids are `u32`. On a synthetic
  stream of eight-word texts the memory of the similar record layer went from about 3.4 KB to 2.1 KB a record, a copy of it
  from 3.1 KB to 1.8 KB. The similarities, the order of the matches and the choices are the same to the bit.

- **`KeyMemory` takes about two fifths less memory** (1.07 KB to 0.58 KB a record on a synthetic stream of short records):
  a settlement's value and record id are shared (`Arc<str>`) by the places that hold it, and a record's index points to the
  slot the memory already holds instead of keeping its own. The decider and each of a keeper's replays hold one. The
  scores, the candidates and the order they come in are the same to the bit, and settling and choosing run no slower.

### Documentation

- **The Python README opens with what Gil is for**, letting a decision model work on fields whose choices cannot be
  written down in advance, whether the answer comes from Gil's own layers or from a judge you plug in.
- **The Python README shows how a table you already have becomes records**: each row a dict in the line's form,
  `gil.records` over the list, and a part of the records taken from the list of dicts, since a `Records` is neither
  indexed nor iterated.
- **The Python README says to score a judge's cases out of sample** — a judge scored on the cases it was fitted on is
  given a promise it does not keep — which answers a layer's `promise` is counted over (`promise_answered`: the answers
  among the latest 5,000 records replayed), and what `Keeper.stale()` returns.

## 0.10.0

### Added

- **Experimental: a threshold for a judge outside Gil, from its scores and what people settled.**
  `replay::select_score_threshold` takes `ScoredDecision`s — an id, when it was settled, the judge's score for its best
  value (`None` when it gave none), whether that value was the settled one, and a weight — and gives the same
  `ThresholdReplay` a memory layer gets: the lowest score down to which every band met the target, the answer rate, and
  the promise. The score is the judge's own scale; only "higher is surer" is assumed. Admit the judge's answers as trusted
  at or above `chosen.threshold` and show `chosen.promise` beside them. It does not choose how often to check the judge or
  where to send what it will not answer.
  Python `gil.select_score_threshold(decisions, target_precision, minimum_answered)` (decisions are dicts with `id`,
  `settled_at`, `score`, `right`, `weight`; given a JSON string or a single dict it raises `TypeError` and names
  `select_score_threshold_json`, the pair that takes a string; numpy scalars are read as the numbers they hold, and a
  value of the wrong kind or a score that is not finite is refused naming the decision's `id` and the field); the
  decisions are replayed by `settled_at` and then `id`, whatever order they arrive in; the C ABI
  `gil_select_score_threshold` (the version of the interface is unchanged: the function is new).
- **Experimental: the score of a judge outside Gil, kept on the settled record.** `Record::scores` (the optional
  per-attribute JSON entry `scores`) holds the score the judge gave the answer that was in view when the attribute was
  settled, on the judge's own scale. It is read only for an attribute whose `sources` entry is `Model`.
  `replay::scored_decisions(records, attribute)` turns such records into the `ScoredDecision`s `select_score_threshold`
  takes — a case settled as `Accept`, `Correct` or `Check` counts, a check as one over the probability it was drawn
  with, `right` being whether the suggested value is the settled one — so a threshold and its promise are chosen from
  the saved records alone. A reopened record carries its scores back, less an attribute's once that attribute is settled
  again. Python `gil.scored_decisions(records, attribute)`; the C ABI `gil_scored_decisions` (the version of the
  interface is unchanged: the function is new). Format: `docs/settled-records.md`. Earlier versions refuse a line that
  carries `scores`, so write it for a reader that knows it.
- **Experimental: the similar record layer for an attribute that takes several values.** `Attribute::similar_elements`
  on a decided `multiple` attribute (which then takes a `memory_threshold`) has `Keeper` choose a threshold for it —
  `replay::select_similar_elements` is the replay alone — and `Keeper::similar_elements` (`Decider::similar_elements`
  without the promise) gives each element the nearest `similar_votes` records hold, by its share of the vote (the
  similarity of the voting records that hold it over the similarity of all of them), at or above the threshold, with the
  promise: `ElementAnswer`. The promise is about one element at a time, not about a whole set. Python
  `Keeper.similar_elements(decider, id, attribute, values, sets)`; the C ABI `gil_keeper_similar_elements` (the version
  of the interface is unchanged: the function is new). On public medical device event reports it stood for the
  problem-code set (5,249 elements over a judged span of 15,000 records, precision 0.987 against a target of 0.9) and on
  public vehicle complaints for the components (1,296 elements, 0.940); on tags of a public question site and the
  adverse reaction sets of public adverse event reports no threshold stood at 0.9. Off by default, and then answers,
  stored tunings and goldens are as they were, to the bit.
- **Experimental: `Keeper::unseen_mass`.** The share of an attribute's next settled values likely to be ones no record
  settled yet (`UnseenMass` — the values settled on exactly one record over the records that settled one, the
  Good-Turing estimate). Python `Keeper.unseen_mass(attribute)`; the C ABI `gil_keeper_unseen_mass`. It changes nothing
  the keeper chooses or the decider answers.
- **Experimental: scoring a value by its strongest key.** `Attribute::key_combine` set to `KeyCombine::Max` has
  the key layer score a value by its strength under its strongest key rather than by its strengths under every key
  added up, so an attribute that repeats another leaves the answers where they were. `KeyCombine::Sum`, the default,
  answers as before, and a schema that sums serializes without the setting. Python: `"key_combine": "max"` on the
  attribute.

- **Experimental: a keeper that says when the answers stopped keeping the promise.** `Keep { watch_realized: true, .. }`
  has `Keeper::stale` give `Stale::Realized` before any other reason when, of an attribute's last `REALIZED_WINDOW`
  (100) answers whose rightness came back — accepted, corrected, or checked against the answer in view — fewer were
  right than the target less `REALIZED_MARGIN` (0.15): what a revision of the code lists nobody named looks like.
  Choosing again does not mend it; naming the edition does. Python: `Keeper(watch_realized=True)`.
- **Experimental: thresholds at least cost per decision.** `ThresholdRule::LeastCost` reads the target as where
  answering pays — a wrong answer costs 1 / (1 − target) entries — fits each layer's best value a calibrated chance of
  being right on the latest records' lookups, lets the more likely layer answer, and chooses the one chance threshold
  where answering costs least. The thresholds carry the `Calibration` (`LayerThresholds::calibration`),
  `Schema::with_layers` puts it on the attribute (`Attribute::calibration`), and the decider then answers with the more
  likely layer where both reach their thresholds; a calibration whose steps do not rise is refused. The isotonic fit is
  shared with the precision fit, which chooses as before. Python: `rule="least_cost"`, `Calibration`.
- **Experimental: how the chosen thresholds answered, value by settled value.** A promise is an average over an
  attribute's values; a value the layers keep taking for another can sit far below it while the average holds.
  `LayerOptions { value_tails: true, .. }` and `Keep { value_tails: true, .. }` have the thresholds chosen carry
  `LayerThresholds::value_tails`: for each value settled on at least `VALUE_TAIL_DECISIONS` (30) of the latest records
  asked about, how many there were, the share the chosen thresholds answered with another value and the value given in
  its place most often (`ValueTail`). It moves no threshold. Python: `select_layers(value_tails=True)`,
  `Keeper(value_tails=True)`, `ValueTail`.
- **Experimental: a keeper that starts again under a new edition of the code lists.** `Keep { restart_on_form_version:
  true, .. }` has the keeper start from nothing when a record arrives under a new `Record::form_version`: the records
  before it leave the decider and the replays, the thresholds chosen on them leave the schema, records of an edition
  left behind are not taken, and `Keeper::form_version` gives the edition kept. Python:
  `Keeper(restart_on_form_version=True)`, `Keeper.form_version`.
- **Experimental: the first record of a batch, chosen and promised apart.** A promise taken on every answer holds for
  the records after a batch's first and can flatter the first, where a source sends records in batches that are right
  or wrong together. `Keep { first_of_batch: true, .. }` has the keeper choose the value layers' thresholds for the first
  records of batches — no other settled record names the batch yet — on their own lookups and the rest on theirs, each
  resting on `minimum_answered`; `Keeper::chosen_first_of_batch` gives them, the schema carries them
  (`Attribute::first_of_batch`, `FirstOfBatch`, `Schema::with_first_of_batch`), and the tuning their promises
  (`first_key_promise`, `first_memory_promise`, `Tuning::promise_first_of_batch`, `first_of_batch_promise_of`).
  `OpenRecord::with_batch` names a record's batch, `snapshot` and `reopen` carry it, and a record that is the first of
  its batch (`OpenRecord::is_first_of_batch`, `Decider::is_first_of_batch`) is answered at the first records'
  thresholds (`Schema::for_first_of_batch`, `Decider::schema_for`). A record that names no batch always counts as a
  first record, so a keeper that chooses apart with no batches named chooses as before for every record. On public
  food inspection records and a quarter of device event reports, 20,000 each, all sixteen choices were the same, to the
  threshold and promise, as two keepers each counting only one kind of record. Python: `Keeper(first_of_batch=True)`, `OpenRecord(batch=...)`,
  `is_first_of_batch`, `Schema.with_first_of_batch` / `for_first_of_batch`, `record_first_of_batch_promise`,
  `first_of_batch_promise_of`.
- **`keeper::Keeper`: the promise-keeping loop as one object.** `Keeper::new(schema, Keep::new(target))` holds the
  records settled and, for each decided attribute that takes one value, the replay as it stands.
  `settle(&mut decider, &records)` puts records into the host's decider and into the next choice; `stale()` is
  `Tuning::stale` on the records settled; `rechoose()` replays only the records settled since the last choice, chooses
  each attribute's thresholds, puts them on `schema()` and captures `tuning()` with their promises — the same
  thresholds, to the bit, as `select_layers` on all the records. A record settled out of order, or
  `remove(&mut decider, id)`, has the next choice replay from the start. Answer with the decider and `schema()`; an
  answer's promise is `tuning().promise_of(attribute, source)`. An attribute with a coarse level has the level's
  thresholds chosen on the same replay, after the value layers' — as `select_coarse` with the value thresholds just
  chosen — put on `schema()` and read with `chosen_coarse(attribute)`, its promises on `tuning()`. Nothing is stored outside the process. On 50,000 public food-inspection records chosen again at every tenth more, the 23 choices
  took 35 s in all against 215 s replaying from the start each time (example `keeper_loop`).
- **A coarse class has a promise of its own.** `Tuning::promise_coarse(attribute, &layers)` records what a coarse
  selection's chosen thresholds promised (`coarse_key_promise` · `coarse_memory_promise`), and
  `coarse_promise_of(attribute, source)` reads it back by the coarse candidate's source. `promise_of` reads the value's
  layers only; before, a coarse candidate's source gave the value layer's promise. Python `record_coarse_promise` ·
  `coarse_promise_of`.
- **Python `gil.Keeper`**, the same loop: `Keeper(schema, target_precision, minimum_answered, counting, rule, threads)`
  · `settle(decider, records)` · `remove(decider, id)` · `stale()` · `settled` · `rechoose(decisions=False)` → `{"tuning",
  "chosen", "coarse", "decisions"?}` · `state()` · `schema` · `tuning`.

### Changed


- **The refusal of an attribute that takes several values names the way on.** `select_layers` (and the pooled and coarse
  selections, in every binding) said only that the similar record layer does not answer such an attribute. It now adds
  that the key layer's threshold for it is chosen with `select_key_fields`. The message still begins with the old text.

### Breaking

- `schema::Attribute` has one more public field, `first_of_batch`, and `tuning::AttributeTuning` six (below); a struct
  literal that names every field names them too (`None`, `false`).

### Fixed

- **`usage::usage` counts a `Reject` settlement as turned down.** A record that names the answer in view and no
  settlement for the attribute was counted as turned down; one that kept the settlement as `Reject` was counted
  nowhere. Both are turned down now.

### Documentation

- **What a promise means in operations terms.** The README says how sure a promise is (one standard error — a
  one-sided 84% bound; `Pooled`, 95%) and reads the usage counts as an automation rate, an error rate, an acceptance
  rate and an override rate; the Python README too.
- **The same quantities in the words of neighbouring fields.** The READMEs read the automation rate as selective
  prediction's coverage, the answered share as a match rate with the rest going to clerical review, the target
  precision as the error tolerance and the chosen threshold as the cutoff, and the replay of settled records as the
  validation sample. No figures.

## 0.9.0

### Changed

- **Breaking: `replay::select_layers` takes `LayerOptions`, and `select_layers_by_rule`, `select_layers_with` and
  `select_layers_by_rule_with` are gone.** The four were one choice with the rule and the decision-record sink each
  optional. Pass `LayerOptions::default()` for what `select_layers` did, `LayerOptions { rule, ..Default::default() }`
  for `select_layers_by_rule`, `LayerOptions { sink: Some(&mut sink), ..Default::default() }` for
  `select_layers_with`, and both fields for `select_layers_by_rule_with`. Python's `select_layers` and the C ABI are
  unchanged.
- **A record reads `settled_at` as a time as well as in ticks.** With `serde`, `Record` takes `settled_at` as ticks or
  as text `yyyy-MM-ddTHH:mm:ss.fffffff±HH:MM` (.NET's round-trip format), and an entry given as null as left out; it
  is written in ticks as before. Python records are read through it, and now refuse a date, time or offset out of
  range (`2025-02-29`, `24:00`, `+15:00`) that they used to turn into ticks.
- **A similar-record lookup over a large memory is split among threads.** When a lookup would add more than 2¹⁸
  products, `LexicalMemory::nearest` splits the rows into up to eight ranges, one a thread, each summed in the same
  order and ranked on its own — the similarities and the leaders are the same to the bit with any number of threads,
  and one thread is used where none are available. Replaying 40,000 public food inspection records took 27 s against
  60 s. The lists keep each row's count of an n-gram rather than its weight, a third less memory.
  `LexicalMemory::with_threads(n)` caps the threads a lookup is split among — 1 keeps it on the caller's thread — for
  a host that answers many requests at once or keeps its own budget of threads; Python takes it as `threads=` on
  `Decider`, `select_layers` and `select_coarse`.
- **Breaking: `usage::usage` counts the settled records, and `usage::Decision` is gone.** The counts read what a record
  keeps of what was in view — `suggested`, `sources`, `promises` — beside how each decided attribute was settled: it
  was answered when the record names the layer the answer came from, or it was accepted or corrected; turned down when
  the answer was in view and nothing was settled; a check is judged against the suggestion kept. A host no longer
  keeps a second list beside the records it saves: put the answer in view on the record, and pass the records —
  `usage(&records)` in Rust, `gil.usage(gil.records(saved))` in Python. The C ABI's `gil_usage` takes a records
  handle.
- **A reopened record keeps what the host kept on it.** `OpenRecord::reopen` used to drop the batch, the suggestions in
  view, their layers and promises, the milliseconds, who settled it and the form's version, so a record reopened to
  settle another attribute lost them from its next snapshot. They come back in each snapshot now, less an attribute's
  entries once that attribute is settled again.

### Added

- **What was in view goes on the record when it is settled.** `Settlement::with_answer(&answer, promise)` and
  `Settlement::with_suggestion(value)` set `Settlement::in_view` (`InView` — value, layer, promise); an open record keeps
  it as the attribute's `suggested`, `sources` and `promises`. A promise out of [0, 1], or a layer of `Source::None`, is
  refused. Python's `OpenRecord.settle` takes `shown=`, `promise=` and `suggested=`; the C ABI's
  `gil_open_record_settle` takes the value, the layer by name and the promise.
- **A Python wheel for musl-based Linux on arm64** (`musllinux_1_2_aarch64`), beside the x86_64 one.
- **A settled record can say what was in view, how long it took and who settled it.** Seven optional entries of the
  line format — `suggested` (the value in view when a decided attribute was settled), `sources` (the layer of the
  answer in view, named as answers name it), `promises` (the precision promised for it then, in [0, 1]), `settle_ms`
  (per attribute, the milliseconds from reaching it to settling it), `open_ms` (the milliseconds the record was open),
  `settled_by` (per attribute, an opaque id of who settled it) and `form_version` (the edition of the code lists, new
  when a value comes to mean something else) — are fields of `Record`, read and written back.
  The replays do not read them, and `usage` reads the first three; they are what a host keeps from its first record so that whether promises
  hold for the answers people saw, what settling costs them and how settlers differ can be measured later. A promise
  out of [0, 1], a layer other than the three and negative milliseconds are refused. Readers before this version refuse a
  line that carries them.
- **A replay's choice goes on the schema in one call, and an answer's promise reads from the tuning by its source.**
  `Schema::with_layers(attribute, &layers)` puts what `select_layers` chose on a decided attribute — the key threshold,
  the memory threshold and its similarity floor, a layer with no chosen threshold left unset — and
  `Schema::with_coarse` does the same on the coarse level for what `select_coarse` chose; both check the result as
  `Schema::new` does. `Tuning::promise_of(attribute, source)` gives the promise of the layer an answer came from
  (`Source::KeyMemory` or `Source::SimilarRecord`). Python has them as `Schema.with_layers` / `Schema.with_coarse`
  (taking what `select_layers` / `select_coarse` returned) and `gil.promise_of(tuning, attribute, answer["source"])`.
  Setting the three fields by hand and matching the source to `key_promise` / `memory_promise` still work.
- **What batches do to a promise.** `Record::batch` names the batch a record was settled in — records settled
  together, several at once from one source. When any of the latest `RECENT_RECORDS` records names one,
  `LayerThresholds::batches` (`BatchCheck`) gives the precision of thresholds chosen on half of them and counted on
  the other half, split by batch and split by record, over `BATCH_SPLITS` splits; how many answers a batch holds; how
  much they are right or wrong together (ICC(1)); and the design effect. Thresholds are chosen as before. Records that
  name no batch write and read as before, and Python records take a `batch` key. On public records the two counts
  differed only where batches were large and right or wrong together (device event reports, design effect about 7:
  1.6 points), not where batches were small (vehicle complaints, 1.5) or not right or wrong together (food
  inspections, 1.1).

### Breaking

- `Record` has seven more public fields (above). A struct literal that names every field needs `..Record::default()`.

## 0.8.0

### Fixed

- **Python: a record that keeps an attribute where its kind does not belong is a `ValueError` and leaves the decider
  usable.** `Decider(schema, records)` and `Decider.put` handed it to the core, which took it for a broken contract
  partway through the change, and the decider could no longer be used; they now check the records first.
- **A lookup of an attribute the schema does not have is refused whatever memory holds.** `Lookup::new` took any
  name, and the key memory's reads (`rank`, `first`, `typed`, `keyed_values`, `key_totals`, `scored`, `catches`)
  answered an unknown name with nothing while the schema's memory was empty and panicked once it held records. It now
  panics at once, naming the attribute.
- **A record or lookup that keeps an attribute where its kind does not belong is refused instead of half-read.** A
  single value for an attribute that takes several values, or a set for one that takes one value, was skipped without a
  word by `KeyMemory::put` (and so `Decider::rebuild` and every replay) and by `Decider::answer` / `answer_with` /
  `answer_one` — the settlement was lost from memory, or the evidence from the answer. They now panic with the attribute
  named, as `OpenRecord::reopen` already did; `Schema::check_placement` tells beforehand.
- **The key layer no longer slows down with the square of an attribute's distinct values.** Gathering each value's score
  under the known keys, and filling the candidates from the attribute's overall values, each searched a growing list
  for every value; an attribute with thousands of values (a product code, say) spent most of an answer there. Answers
  and threshold selections are unchanged — the same values, scores and order — and on two public replays of 10,000
  decisions each, a replay of answers took 38% and 67% of the time it did.
- **The similar record lookup is quicker without changing its answers**: the rows' norms sit beside the rows, and the
  sorts that break ties (the lookup's, the key layer's, replay orders) read their tie-breakers only on a tie. On 10,000
  lookups over 20,000 remembered texts, 22.4 s became 17.9 s.
- **Remembering a record again or forgetting one no longer walks the lists of every n-gram it holds.** A decider
  forgets and remembers a record's text each time the record is settled, and each time the similar record memory took
  the record out of the list of each of its n-grams by searching it — for an n-gram every record shares (an attribute's
  name), the whole memory — and the lists lost their order, so later lookups wrote their sums all over memory. Rows now
  keep a slot of their own: a row replaced or forgotten leaves its entries behind until they pass an eighth of the live
  ones, and the lists are rebuilt in order. Answers are unchanged to the bit. Over 20,000 remembered texts, remembering
  each again took 1.2 s instead of 14.6 s, and 10,000 lookups after that took 19.5 s instead of 29.8 s (17.1 s instead
  of 22.8 s on a memory remembered once).
- **The key layer folds each key's settlements as they arrive instead of again on every look.** Every score sorted all
  the settlements under each of the record's keys and weighed them from the earliest, so a replay that chooses
  thresholds — a look per record for every record before it — spent most of its time sorting. Each key now keeps its
  weights folded as settlements arrive in order and its shares until the next change; one that arrives out of order or
  is taken away has the fold run again once, on the next look. Scores are unchanged to the bit. On two public replays
  of 10,000 decisions each, choosing the thresholds took 74% and 80% of the time it did.

### Added

- **`Settlement::new(kind, value, values, probability)`: a settlement of a kind known only at run time, from the parts it
  needs.** It refuses, with a message, a part the kind needs and lacks and a check's probability outside (0, 1] — the
  rules a binding used to repeat. The Python package's `OpenRecord.settle` now builds its settlements with it (no change
  in what it accepts).
- **`OpenRecord::check_observe` and `OpenRecord::check_settle`: what `observe` and `settle` would refuse, told before
  anything changes** — an attribute the schema does not have, one of the other role, a settlement of the other kind of
  attribute — as a `ContractViolation` with the message the call panics with. Both calls check through them, so the
  rule lives in one place. Also `Schema::find`, the attribute named, if there is one.
- **`Decider::remove(schema, record)`: takes a record out of both memories** — a record the host deleted, without
  rebuilding. The key memory is then as if it had never been put; the similar record memory never offers it again
  (its similarities follow the lexical memory's periodic refresh, so they can differ slightly from a rebuild's).
- **`Decider::answer_with`: `Decider::answer` with each lookup's decision record handed to a sink**, in the answers'
  order — for a host that keeps them to recount its thresholds later.
- **`OpenRecord::answer_with`: `OpenRecord::answer` with each lookup's decision record handed to a sink**, as
  `Decider::answer_with` does for a stateless answer.
- **`AskPlanner::attribute`: the decided attribute a planner plans for** — so that a host holding several planners can
  hand each answer to its own.
- **Python: `Decider.remove(schema, record_id)` and `Decider.answer_with_decision(...)`** — the same two in the Python
  package: a deleted record taken out without a rebuild, and an answer returned with its lookup's decision record.
- **Python: `OpenRecord.answer_with_decisions(decider)`** — an open record's answers, each with its lookup's decision
  record.
- **Python: the replay constants** `RECENT_RECORDS`, `POOLED_STANDARD_ERRORS`, `POOLED_RECENT_LOOKUPS` and
  `POOLED_RECENT_ANSWERS`, as the crate has them — how far back a choice's promise and the pooled rule look.

### Changed

- **Breaking: the answer sources `Source::SettledFieldMemory` and `Source::SimilarDocument` are `Source::KeyMemory` and
  `Source::SimilarRecord`**, in the crate's vocabulary — in Rust, in what `Source::name` and the `serde` feature write
  (`"KeyMemory"`, `"SimilarRecord"`), and in the strings Python answers carry. A host that stored answers or decision
  records replaces the two strings. `Model` is unchanged. The C ABI's values are unchanged; its constants are
  `GIL_SOURCE_KEY_MEMORY` and `GIL_SOURCE_SIMILAR_RECORD`.
- **Breaking: `replay::RECENT_DOCUMENTS` is `replay::RECENT_RECORDS`**, in the crate's vocabulary. Same value.
- **Python: a threshold selection refused by the core's contract raises `ValueError` with the core's own message** —
  an attribute that is not decided (`'a' is not a decided attribute`), a target outside (0, 1], an attribute with no
  coarse level. The binding no longer repeats those checks with wording of its own, and the key attributes' and
  concentrations' selections now raise `ValueError` for them too instead of a panic.
- **Python: a defect while a decider or record changes now makes them unusable instead of leaving them half-changed.**
  `Decider.put`, `OpenRecord.observe` and `OpenRecord.settle` check their contract first (still `ValueError`, after
  which both objects are as they were); if the core then fails partway, they raise `RuntimeError`, and every later call
  on the decider and the record raises `RuntimeError` too — build them again.
- **A schema whose coarse level has an empty class table or gives a value a blank class is refused**, as the
  reference implementation does. Such a schema used to be accepted; the Python `Schema` and the .NET native binding's
  schema refuse it too, since both check through the core.
- **Breaking: `AskPlanner` keeps the schema it was made for; `learn(decider, record)` no longer takes one.** A planner
  given another schema to learn with learned from that schema's settings while its cached class sizes stayed those of
  the first. Drop the schema argument: `planner.learn(&decider, &schema, &record)` becomes
  `planner.learn(&decider, &record)`; `AskPlanner::schema()` reads it back. The Python and .NET bindings' calls are
  unchanged.
- **Breaking: a `Schema` is checked when it is made.** Its fields were public and nothing in the crate called
  `Schema::check`, so a schema built in Rust that broke a rule (a key attribute it does not rest on, no decided
  attribute, a dependency on an attribute it does not have, …) was used as it was and failed later or behaved oddly.
  Now no invalid schema can exist:
  - `Schema { name, attributes }` becomes `Schema::new(name, attributes)?`, which returns the message of the first rule
    broken — the same messages `check` gave.
  - `schema.check()` is gone: a schema in hand has passed it.
  - The fields are private: read them with `schema.name()` and `schema.attributes()`. To change a schema, build the
    attributes again (`schema.attributes().to_vec()`, edit, `Schema::new(schema.name(), attributes)?`).
  - Deserializing (feature `serde`) refuses a schema that breaks a rule, with the same message; the JSON form is
    unchanged.
  - `Tuning::apply(&self, schema: &Schema) -> Result<Schema, String>` returns the tuned schema instead of changing one
    in place, and refuses a result that breaks a rule — a tuning chosen for another schema may name key attributes this
    one does not have.

  The Python and .NET bindings already checked every schema they read; a schema that breaks a rule is still refused
  (`ValueError`, `ArgumentException`), now with the message prefixed by `a schema does not read:` and followed by where
  in the JSON reading stopped. Applying a tuning that would break the schema still raises `ValueError` in Python, and
  now throws `ArgumentException` in .NET, where the tuned schema used to be handed out unchecked.

### Documentation

- The figures for `Pooled` (eight forward replays, 0.8 target) are now those of the rule as published, which reaches
  back while the thresholds as they stand answer too few lookups: 1.10–1.80 times as many answers as `EveryBand`, 1.55
  in the middle. The figures given before, 0.92–1.80 and 1.52, were of a near variant that counted the answers each
  earlier choice had actually given, which differs only where answers are few; the target held and no attribute broke
  under either.
- `docs/settled-records.md` specifies the settled-record line every binding reads — its entries, why the time and
  the kind of settlement matter, and what an application should keep before it uses Gil — and the READMEs point to
  it.
- The Python README's "Keeping a tuning" is a worked loop: put the chosen thresholds (and the similarity floor) on the
  schema, keep the tuning with its promises, check it at start-up, and count `usage` against the promise of the
  layer each answer came from. `capture_tuning` and `tuning_stale` say that `settled` is the number of records.

## 0.7.0

### Added

- **`ask_planner::AskPlanner`: which observed attribute to ask a person for first, so that a decided attribute gets
  answered.** It learns from settled records, in settlement order, what asking each attribute gained per character typed
  (`learn`), and advises an open record's missing attributes by that gain, marking those worth asking within a budget
  of the typing asking every time would take (`advise` → `AskAdvice`). Experimental, as in the .NET library, whose
  `AskPlanner` it reproduces to the bit (a new golden, `tests/fixtures/core/ask.jsonl`). Python: `gil.AskPlanner`
  (`learn(decider, record)` · `advise(answer, values)`).
- **Python: `Decider.put(schema, records)` and `Decider.answer(schema, id, attribute, values, sets=None)`.** `put` adds
  records settled later than those the memories hold — what learning in settlement order needs. `answer` is one open
  decided attribute's answer from the values given, writing nothing to memory (the core's `Decider::answer_one`); an
  `OpenRecord` puts its record into memory with each change.

## 0.6.0

### Added

- **`replay::ThresholdRule` and `replay::select_layers_by_rule` (`_with`): choose an attribute's two thresholds for a
  target on its answers together.** `ThresholdRule::EveryBand` is the rule of `select_layers`, unchanged.
  `ThresholdRule::Pooled` chooses the key and memory thresholds as the pair that answers the most of the attribute's
  latest `POOLED_RECENT_LOOKUPS` lookups while the precision of all those answers holds the target at the bottom of its
  Wilson interval at `POOLED_STANDARD_ERRORS` (1.645) standard errors, reaching back while the attribute's current
  thresholds answered fewer than `POOLED_RECENT_ANSWERS` of them. Python: `select_layers(..., rule="pooled")`. The
  same rule as the .NET library's `ThresholdRule.Pooled`, to the bit.

### Documentation

- How to choose `replay::Choice::target_precision` from what a wrong answer costs: answering pays only above
  `1 − 1/ρ` when a wrong value costs ρ entries (README, rustdoc).
- `replay::select_key_concentrations`: a concentration under 0.01 can mean an attribute written from the decided value.

## 0.5.0

### Breaking

- `SettlementKind` has two more variants (below): a `match` over it that names every kind needs arms for
  `AcceptOther` and `CorrectOther`.

### Added

- **A value a person settled over a suggestion that was not the decider's.** A host may show its own suggestion — its
  own model's, a rule's, a default — in place of an answer. `SettlementKind::AcceptOther` (kept) and
  `SettlementKind::CorrectOther` (changed), with `Settlement::accept_other` and `Settlement::correct_other`: memory
  learns the value and choosing thresholds counts it as it counts the others, but it grades no answer. Settling such a
  value as `Enter` would put it among the values settled with nothing in view, and as `Fill` would keep it out of
  memory. A value the host's model gave the decider through `offer_external` comes back in the answer, and taking that
  answer stays an `Accept`. `usage` counts the two on their own (`accepted_other`, `corrected_other`), outside the
  realized precision. Python reads both names in a record's `settlements`.
- **`serde` feature** (off by default): `Serialize` and `Deserialize` for `Schema`, `Attribute`, `CoarseLevel`,
  `AttributeRole`, `AttributePolicy`, `Record`, `Settlement`, `SettlementKind`, `Tuning`, `AttributeTuning`, `Stale`
  and `AttributeUsage` — a host keeps tunings and snapshots without a copy of their shape. The form is the one the
  Python bindings read: Rust field names, snake-case roles and policies, settlement kinds by name, settings left out
  taking `Attribute::new`'s defaults, unknown settings refused.
- `serde` also covers the replay results (`ThresholdChoice` · `ThresholdReplay` · `KeyState` · `LayerThresholds` ·
  `TypedKeyThresholds` · `KeyFieldsTrial` · `KeyFieldsChoice`), the decision records (`DecisionRecord` and its looks)
  and the answers (`Answer` · `Candidate` · `Evidence` — `{"key": {"attribute", "value"}}` or `{"record": {"id",
  "similarity"}}` · `ExternalCandidate` · `key_memory::Key`), with `Source` written as the reference names the layers
  (`SettledFieldMemory`, `SimilarDocument`, `Model`) — a host passes an answer on as it is.

- **Python: answering a record while its values arrive, tunings and usage.** `gil.Decider` (the memories, from
  settled records) and `gil.OpenRecord` (`observe` · `settle` by kind name · `answer` · `answer_partial` ·
  `offer_external` · `snapshot` · `reopen`), with answers as typed dictionaries (candidates with structured evidence,
  policy, `needs_external`); `gil.capture_tuning` · `gil.record_promise` · `gil.apply_tuning` · `gil.tuning_stale`; and
  `gil.usage`. A call the core refuses raises `ValueError` with the core's message.

### Changed

- Python: decision records also carry `typed` (on a typed replay) and `answered` (what a suggestion answered), as the
  core's records do; results are written through the core's `serde` form.
- Python: schemas and records are read through the core's `serde` form. An unknown or missing setting is now reported
  in serde's words (``unknown field `colour` `` · ``missing field `role` ``); what reads is unchanged — times as text
  or ticks, entries given as `None` left out.

## 0.4.0

### Breaking

- **The core speaks its own vocabulary, not a form's.** Gil decides attributes of records in many shapes — issues,
  log lines, patents as well as forms — so the public names say so. Renamed in Rust and Python; behaviour, scores and
  choices are unchanged (the goldens reproduce bit for bit). What to do — replace the names:

  | Up to 0.3.0 | Now |
  |---|---|
  | `gil::form` · `Form` · `Field` · `Role::{Observed, Judged}` | `gil::schema` · `Schema` · `Attribute` · `AttributeRole::{Observed, Decided}` |
  | `Form::fields` · `Form::field(name)` | `Schema::attributes` · `Schema::attribute(name)` |
  | `Document` | `Record` |
  | `gil::form_resolver` · `FormResolver` · `Suggestion` | `gil::decider` · `Decider` · `Answer` |
  | `FormResolver::suggest` · `suggest_one` · `suggest_one_with` | `Decider::answer` · `answer_one` · `answer_one_with` |
  | `gil::field_memory` · `FieldMemory` | `gil::key_memory` · `KeyMemory` |
  | `gil::threshold_selection` | `gil::replay` |
  | `Field::similar_document_votes` · `memory_similarity_floor` | `Attribute::similar_votes` · `memory_floor` (also on `CoarseLevel`) |
  | `Lookup::form` · `Lookup::field` · `DecisionRecord::field` · `SimilarLook::document` | `Lookup::schema` · `Lookup::attribute` · `DecisionRecord::attribute` · `SimilarLook::record` |
  | `FormResolver::new(field_memory, document_memory)` | `Decider::new(key_memory, record_memory)` |

  Python: `gil.Form` → `gil.Schema`, `gil.Documents` → `gil.Records`, `gil.documents(...)` → `gil.records(...)`,
  `check_form` → `check_schema`; every `field` argument is `attribute`; the flag that returns decision records is
  `decisions=` (was `records=`). A schema's JSON is `{"name": ..., "attributes": [{"name": ..., "role": "observed" |
  "decided", ...}]}` (was `fields` · `judged`), with `similar_votes` · `memory_floor` for the renamed settings. A
  decision record's `field` is `attribute`, and a similar look's `document` is `record`. Records' JSON lines are
  unchanged.
- **A candidate's evidence is structured.** `decider::Candidate::evidence` is `Option<Evidence>` —
  `Evidence::Key(Key { attribute, value })` for a key (the value as the key memory keeps it, normalized and cut to the
  key length) or `Evidence::Record { id, similarity }` for a similar record — in place of the string
  `"attribute: value"` or the record id. What to do: match on it; `to_string()` gives the old text. Likewise
  `key_memory::Candidate::evidence` is `Option<Key>` and `KeyMemory::keyed_values` returns `Key`s. Decision records keep
  the text (`KeyLook::key`).
- **Python rejects a schema the core would not take**: no decided attribute, a duplicate name, settings on an attribute
  they do not fit (see `Schema::check`). Such a schema used to read and fail later or behave oddly.

### Added

- **`open_record::OpenRecord`** — a record while its values arrive, as the .NET `FormSession` keeps one: `observe` an
  observed attribute, `settle` a decided one (with the time it happened — the core keeps no clock), and get fresh
  answers for the attributes whose evidence changed; `answer`, `answer_partial` (a value seen in part, such as typed
  text), `snapshot` (the record to save, with the order its values arrived in and how each was settled) and `reopen`
  (a saved record as its snapshot left it). Rejected attributes stay closed until reverted or settled; an attribute
  that takes several values stays open once settled.
- **`Attribute::candidates_from`** — another attribute whose value in the same record bounds this one's domain (for an
  attribute that takes several values, the values chosen in it): every layer, an external judgement and every replay
  offer only values inside it once it has a value; while it is empty the domain is not narrowed. `Attribute::admits_in`
  answers for a record; `admits` keeps answering for `candidates` alone. Python reads it as `"candidates_from"`; a
  schema whose attribute takes its candidates from itself or from an unknown attribute is rejected.
- **`Schema::check`** — the rules the .NET library applies when a form is made: unique names, at least one decided
  attribute, settings that fit their attribute, dependencies · key attributes · key concentrations · `candidates_from`
  that name other attributes. The Python binding applies it to every schema it reads.
- **`tuning::Tuning`** — the settings the replays chose for a schema as one plain record a host keeps between runs:
  per decided attribute the key attributes, key concentrations, key · typed key · memory thresholds, floor and coarse
  thresholds, with the promises the replays made (`Tuning::promise`), plus the crate version, a fingerprint of the
  settings the choice rests on (`tuning::fingerprint`) and how many records were settled. `Tuning::capture` takes it
  from a schema, `Tuning::apply` puts it back, and **`Tuning::stale`** says when to choose again: another crate version
  (`tuning::VERSION`), a changed setting the choice rests on (role, domain, dependencies, votes, coarse level …), or
  settled records grown or shrunk by a tenth since the choice.
- **`usage::usage`** — what the answers came to, counted without content, per attribute: decisions, answered and
  abstained, accepted · corrected · rejected · filled · checked (and how many checks agreed) · entered, the realized
  precision (`AttributeUsage::realized` — accepts right, corrections wrong, checks weighted by one ÷ their probability;
  fills and rejects left out) against the mean promise (`AttributeUsage::promise`). An answered decision settled as
  entered — a host reporting its own answers' acceptance as entry, which grades the answers on themselves — is counted
  apart (`entered_over_answer`) and should stay 0.
- **`schema::Settlement`** — `accept` · `correct` · `enter` · `fill` · `check(value, probability)` · `restore` · `set`
  · `restore_set` · `reject` · `revert`.
- **`schema::AttributePolicy`** (`Suggest` · `ConfirmRequired` · `Off`) on `Attribute::policy`: an attribute that is
  off is never answered; every `Answer` carries its attribute's policy, so a host fills on its own only what does not
  require confirmation. Python reads it as `"policy": "suggest" | "confirm_required" | "off"`.
- **External judgement without a callback.** Where neither memory has evidence and nothing is typed,
  `Answer::needs_external` carries the (attribute, value) pairs a model would read — in the order they arrived, or the
  schema's order without a history. The host asks its model, or does not, and hands the ranked values back with
  `Decider::offer_external` (or `OpenRecord::offer_external`): they join the candidates after the values a memory
  trusts and before the guesses (`Source::External`), values outside the attribute's domain or already chosen left
  out. `Schema::evidence_values` gives the same pairs; `Lookup::arrival` orders them.

## 0.3.0

### Breaking

- **Renamed.** The Rust crate and the Python package are published as `iyulab-gil` and imported as `gil`; they were
  `gilfit` up to 0.2.0, and `gilfit` 0.1.0 and 0.2.0 are yanked. The API is unchanged. What to do:
  - Rust: depend on `iyulab-gil = "0.3"` and write `use gil::…` in place of `use gilfit::…`.
  - Python: `pip install iyulab-gil` (uninstall `gilfit`) and `import gil` in place of `import gilfit`. The package is
    `gil`, the same name as another distribution on PyPI; do not install both into one environment.
- The repository is https://github.com/iyulab/gil again; the `gilfit` address redirects.

## 0.2.0

### Rust crate

- No changes; published with the Python package, which shares the version line.

### Python package

- **Added** `gilfit.select_key_fields`: chooses the fields that should key a judged field by replaying its key layer —
  each field alone, then greedy additions while the gain over the target precision grows — the same choice the core's
  `select_key_fields` and the .NET `ThresholdSelection.SelectKeyFields` make. Set its `key_fields` on the judged field
  before `select_layers`. Without it a field that happened to settle with one value for a while keys every later
  document that shares the value, and the key layer can answer below the promise its replay made. Results are typed
  (`KeyFieldsChoice`, `KeyFieldsTrial`, `TypedKeyThresholds`); `typed_longest` counts the answers while a person types,
  as in the core.
- **Added** `gilfit.select_key_concentrations` (how readily each key field's keys are believed after a few
  settlements — set as the field's `key_concentrations`) and `gilfit.select_coarse` (the coarse level's thresholds on
  the lookups the value layers leave, with decision records). With `select_key_fields` and `select_layers` the Python
  package now covers each step of choosing a field's settings that the core and the .NET library offer, except typed
  key thresholds on their own (`select_key_fields(typed_longest=…)` returns them with the key fields).
- Decision records carry `coarse` (`CoarseLook`): on a coarse replay, the class the keys back, the class the similar
  documents vote for and whether the value layers answered; `None` on other replays.

## 0.1.0

First release.

### Rust crate

- **Text** — normalization, keys and character n-grams as `docs/text-normalization.md` specifies; typed text and
  prefixes count Unicode scalar values.
- **Settled field memory** — values settled together, weighted toward the more recent, for fields that take one value
  or several; values a field must not miss hold the layers back where they were settled under the document's keys.
- **Lexical document memory** — the nearest settled documents by character n-gram TF-IDF cosine, looked up through an
  index of the n-grams each remembered text holds, vote for a value; no model.
- **Threshold choice by replay** — key, similar document, coarse level and typed key thresholds, chosen by replaying
  the settled documents in the order they were settled, each with the promise a replay of that many answers can make;
  key fields chosen by the gain over the target, and key concentrations.
- **Form resolver** — keeps both memories up to date as documents are settled and suggests each open judged field:
  trusted values first, then guesses, the coarse class when no layer answered, and suggestions while a person types.
- **Decision records** — replays and suggestions hand every lookup to a caller's sink (`select_layers_with`,
  `select_coarse_with`, `select_typed_key_thresholds_with`, `suggest_one_with`).
- The core does no I/O. It reproduces the .NET library's language-neutral goldens (`tests/fixtures/core`) to the bit.
  Minimum Rust version 1.90.
- Not carried over from the .NET library yet: a model layer and telemetry.

### Python package

- `gilfit.select_layers` replays settled documents and returns the key and similar document threshold replays with
  the decision records they rest on, as typed dictionaries (`LayerThresholds`, `DecisionRecord`); `Form` and documents
  are read from JSON (`Form.from_dict`, `Form.from_json`, `documents`, `read_records`).
- Typed (`py.typed`, stubs for the extension module). One wheel per platform for Python 3.11 and later (abi3).
