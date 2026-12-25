"""Python bindings for the Gil decision core (published as ``iyulab-gil``).

Replays settled records to choose how far each layer's answers can be trusted, and hands back the decision
records the choice rests on — one per record asked about, in settlement order.

    import gil

    schema = gil.Schema.from_json(text)      # the schema and its attributes' settings
    records = gil.read_records(path)         # settled records, one JSON object per line
    thresholds, decisions = gil.select_layers(schema, "team", records, target_precision=0.8)

An open record answers while its values arrive, from a decider whose memories hold the settled records:

    decider = gil.Decider(schema, records)
    record = gil.OpenRecord(schema, "t9", settled_at=now)
    answers = record.observe(decider, "summary", "vpn drops")
    record.settle(decider, "team", "Accept", now, value="network")
    saved = record.snapshot()
"""

from __future__ import annotations

import json
import math
import re
from collections.abc import Iterable, Mapping
from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from typing import Any, Literal, NotRequired, Required, TypedDict, cast

from gil._gil import AskPlanner as _AskPlanner
from gil._gil import Decider as _Decider
from gil._gil import Keeper as _Keeper
from gil._gil import OpenRecord as _OpenRecord
from gil._gil import (
    POOLED_RECENT_ANSWERS,
    POOLED_RECENT_LOOKUPS,
    POOLED_STANDARD_ERRORS,
    RECENT_RECORDS,
    Records,
    __version__,
    check_schema,
    held_decisions_json,
    realized_values_json,
    schema_with_layers_json,
    scored_decisions_json,
    select_coarse_json,
    select_held_threshold_json,
    select_key_concentrations_json,
    select_key_fields_json,
    select_layers_json,
    select_score_threshold_json,
    settled_count_json,
    stale_realized_json,
    tuning_apply_json,
    tuning_capture_json,
    tuning_promise_json,
    tuning_stale_carried_json,
    tuning_stale_json,
    usage_json,
)

__all__ = [
    "POOLED_RECENT_ANSWERS",
    "POOLED_RECENT_LOOKUPS",
    "POOLED_STANDARD_ERRORS",
    "RECENT_RECORDS",
    "Answer",
    "Answered",
    "AskAdvice",
    "AskPlanner",
    "AttributeUsage",
    "BatchCheck",
    "Catching",
    "Candidate",
    "CoarseLook",
    "Decider",
    "DecisionRecord",
    "ExternalCandidate",
    "HeldReplay",
    "JudgedDecision",
    "Keeper",
    "KeeperChoice",
    "KeyFieldsChoice",
    "KeyFieldsTrial",
    "KeyLook",
    "KeyState",
    "LayerThresholds",
    "OpenRecord",
    "PromiseDisplay",
    "Reach",
    "RealizedValue",
    "Records",
    "Schema",
    "SimilarLook",
    "ThresholdChoice",
    "ThresholdReplay",
    "TypedKeyThresholds",
    "TypedLook",
    "__version__",
    "apply_tuning",
    "capture_tuning",
    "coarse_promise_of",
    "count_settled",
    "promise_of",
    "read_records",
    "realized_values",
    "record_coarse_promise",
    "record_promise",
    "records",
    "held_decisions",
    "scored_decisions",
    "select_coarse",
    "select_key_concentrations",
    "select_key_fields",
    "select_layers",
    "select_held_threshold",
    "select_score_threshold",
    "stale_realized",
    "tuning_stale",
    "tuning_stale_carried",
    "usage",
]


class ThresholdChoice(TypedDict):
    """A threshold a replay chose, with the precision and promise of the answers down to it.

    ``optimism`` is how much ``promise`` was lowered because a threshold picked for doing well on some answers does less
    well on the next: what promises made the same way earlier in the history turned out too high by, 0 when they did not."""

    threshold: float
    precision: float
    answer_rate: float
    answered: int
    lookups: int
    answered_weight: float
    effective_answered: float
    similarity_floor: float | None
    promise: float
    promise_answered: float
    optimism: float


class KeyState(TypedDict):
    """The state under one key that backed a best value: its lookups, answers and precision."""

    key: str
    lookups: int
    answered: int
    precision: float | None
    answering: bool
    answered_weight: float
    effective_answered: float


class Reach(TypedDict):
    """What every answer a replay found is worth, taken together — the amount ``minimum_answered`` is judged against.

    ``effective_answered`` is ``answered_weight² ÷ Σ weight²``: the answer count when every answer weighs the same, fewer
    when a few weigh far more (a case drawn for a check counts as many decisions as its draw probability is small). Of the
    raw count only ``ThresholdReplay["candidates"]`` says."""

    answered_weight: float
    effective_answered: float


class ThresholdReplay(TypedDict):
    """One layer's replay: the chosen and most precise thresholds, and for a key layer the state under each key.

    ``absence`` says why ``chosen`` is ``None``, the first cause that holds: no lookup reached the layer
    (``"NothingToReplay"``), none found a candidate at any score (``"NoCandidate"``), the answers are worth fewer than
    ``minimum_answered`` even at the lowest score (``"TooFewAnswers"``), or answers enough were found but some band fell
    short of ``target_precision`` — or, under another rule than ``every_band``, the rule took none (``"TargetNotMet"``).
    A layer with no threshold gives no answer, so this is also why it abstains. ``None`` when a threshold was chosen."""

    chosen: ThresholdChoice | None
    absence: Literal["NothingToReplay", "NoCandidate", "TooFewAnswers", "TargetNotMet"] | None
    most_precise: ThresholdChoice | None
    lookups: int
    candidates: int
    reach: Reach | None
    keys: list[KeyState] | None


class BatchCheck(TypedDict):
    """What the batches among the latest records do to a promise — see the crate's ``BatchCheck``.

    Thresholds chosen on half of the latest records and counted on the other half, split by batch and split by record;
    ``across_records`` above ``across_batches`` beyond chance means the batches flatter the promise.
    """

    across_batches: float | None
    across_batches_answered: int
    across_records: float | None
    across_records_answered: int
    batches: int
    batch_size: float | None
    correlation: float | None
    design_effect: float | None


class _Layers(TypedDict):
    key: ThresholdReplay
    memory: ThresholdReplay


class LayerThresholds(_Layers, total=False):
    """The key layer's replay and the memory layer's, chosen on what the key threshold would not have answered.

    ``batches`` is there only when some of the latest records name their ``batch``.
    """

    batches: BatchCheck


class TypedKeyThresholds(TypedDict):
    """The key layer's replays while a person types: one for each length typed, from one character up."""

    by_length: list[ThresholdReplay]


class Catching(TypedDict):
    """What a set of key attributes does to the values an attribute must not miss (``must_catch``), in decisions, at the
    set's own threshold.

    ``missed`` counts the answers given where one of those values was settled and the answer is none of them,
    ``missed_by_all_fields`` the same with every attribute the attribute rests on as its keys, and ``released`` the answers
    given to records that would have been held back with every such attribute as a key."""

    missed: float
    missed_by_all_fields: float
    released: float


class KeyFieldsTrial(TypedDict):
    """One set of attributes tried as a decided attribute's key attributes, and how its key layer replayed."""

    key_fields: list[str]
    replay: ThresholdReplay
    typed: TypedKeyThresholds | None
    catching: Catching | None


class KeyFieldsChoice(TypedDict):
    """The attributes that should key a decided attribute, chosen by replaying its key layer.

    ``key_fields`` is ``None`` when no narrower set gained more than every attribute the decided attribute rests on — leave the
    attribute's key attributes unset then. ``catching`` is ``None`` unless the attribute has a ``must_catch``; a set that
    misses more of those values in the replay than every such attribute together is never the choice.
    """

    key_fields: list[str] | None
    chosen: ThresholdReplay
    all_fields: ThresholdReplay
    trials: list[KeyFieldsTrial]
    typed: TypedKeyThresholds | None
    catching: Catching | None


class KeyLook(TypedDict):
    """What the key layer found for one lookup, whatever the threshold."""

    strength: float
    value: str
    correct: bool | None
    key: str
    caught: bool


class SimilarLook(TypedDict):
    """What the similar record vote came to for one lookup, whatever the threshold."""

    score: float
    value: str
    record: str
    correct: bool | None
    nearest: float
    voted: bool


class CoarseLook(TypedDict):
    """On a coarse replay, what the attribute's coarse level made of a lookup: the class the keys back and the class the
    similar records vote for (each as ``value``), and whether the value layers answered at the attribute's thresholds."""

    value_answered: bool
    keys: KeyLook | None
    vote: SimilarLook | None


class TypedLook(TypedDict):
    """On a typed replay, the key layer's best value with some of the settled value typed."""

    strength: float
    value: str
    correct: bool


class Answered(TypedDict):
    """What a suggestion answered: the first candidate, when a layer trusted it, and the threshold the layer held it to —
    ``None`` while a person types, when the key layer is held to the threshold for that many characters."""

    layer: str
    value: str
    threshold: float | None


class DecisionRecord(TypedDict):
    """One record asked about on a replay: what each layer made of it and what it was settled as."""

    record: str
    attribute: str
    order: int | None
    weight: float
    key: KeyLook | None
    similar: SimilarLook | None
    coarse: CoarseLook | None
    typed: list[TypedLook | None] | None
    answered: Answered | None
    settled: str | None
    settlement: str | None
    probability: float | None


class Schema:
    """A schema: its name and attributes, as JSON ``{"name": ..., "attributes": [{"name": ..., "role": "observed" | "decided", ...}]}``.

    An attribute's optional settings are those of the core's ``Attribute`` (``key_fields``, ``key_threshold``,
    ``memory_threshold``, ``similar_votes``, ``coarse`` …); an unknown setting is an error.
    """

    __slots__ = ("_json",)

    def __init__(self, text: str) -> None:
        check_schema(text)
        self._json = text

    @classmethod
    def from_json(cls, text: str) -> Schema:
        return cls(text)

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> Schema:
        return cls(json.dumps(value, ensure_ascii=False))

    @property
    def json(self) -> str:
        return self._json

    def with_layers(self, attribute: str, layers: LayerThresholds) -> Schema:
        """The schema with what :func:`select_layers` chose put on the decided ``attribute``: the key layer's
        ``threshold`` as ``key_threshold``, the similar record layer's as ``memory_threshold`` with its
        ``similarity_floor`` as ``memory_floor``. A layer with no ``chosen`` threshold is left unset, so it does not
        answer the attribute. Raises ``ValueError`` for an attribute the schema does not have or that is not decided, or
        a result that breaks a schema rule."""
        return Schema(
            schema_with_layers_json(self._json, attribute, json.dumps(layers), False)
        )

    def with_coarse(self, attribute: str, layers: LayerThresholds) -> Schema:
        """As :meth:`with_layers`, for what :func:`select_coarse` chose: the thresholds go on the attribute's
        ``coarse`` level; ``ValueError`` too for an attribute with none."""
        return Schema(
            schema_with_layers_json(self._json, attribute, json.dumps(layers), True)
        )


def _schema_json(schema: object) -> str:
    """The JSON of ``schema``; anything but a :class:`Schema` is named by its kind, not by a missing attribute."""
    if not isinstance(schema, Schema):
        raise TypeError(f"expected Schema, got {type(schema).__name__}")
    return schema.json


def _decider_inner(decider: object) -> _Decider:
    """The core decider behind ``decider``; anything but a :class:`Decider` is named by its kind."""
    if not isinstance(decider, Decider):
        raise TypeError(f"expected Decider, got {type(decider).__name__}")
    return decider._inner


def records(items: Iterable[dict[str, Any]]) -> Records:
    """Settled records from dictionaries, in settlement order.

    Each has ``id``, ``settled_at`` (``yyyy-MM-ddTHH:mm:ss[.fffffff](Z|±HH:MM)`` or 100-nanosecond ticks since the Unix
    epoch) and ``values``; ``sets``, ``settlements``, ``probabilities``, ``arrival`` and ``batch`` (the batch the
    record was settled in, for ``select_layers`` to count what batches do to its promise) are optional, as are what the
    host saw and timed — ``suggested``, ``sources``, ``promises``, ``settle_ms``, ``open_ms``, ``settled_by``,
    ``promise_shown`` and ``form_version`` (see the line format in ``docs/settled-records.md``).
    """
    return Records.from_json_lines(
        "\n".join(json.dumps(item, ensure_ascii=False) for item in items)
    )


def read_records(path: str | Path) -> Records:
    """Settled records from a file of JSON lines, one record per line, in settlement order."""
    return Records.from_json_lines(Path(path).read_text(encoding="utf-8"))


def select_layers(
    schema: Schema,
    attribute: str,
    records: Records,
    target_precision: float = 0.8,
    minimum_answered: int = 10,
    counting: Iterable[str] | None = None,
    decisions: bool = True,
    rule: Literal["every_band", "pooled"] = "every_band",
    threads: int | None = None,
    uncounted_batches: Iterable[str] | None = None,
    key_optimism: float = 0.0,
) -> tuple[LayerThresholds, list[DecisionRecord] | None]:
    """Replays ``records`` and chooses ``attribute``'s key and memory thresholds.

    Returns the two replays (``{"key": ..., "memory": ...}``, each with its ``chosen`` threshold) and, unless
    ``decisions`` is false, the decision records: what the key layer and the similar record vote made of each record
    asked about, whatever the thresholds, with the value it was settled as.

    ``rule`` is how the two thresholds are chosen: ``"every_band"`` (each layer on its own, every band of its answers
    at the target) or ``"pooled"`` (the pair answering the most of the attribute's latest lookups while all their
    answers together hold the target at the bottom of their Wilson interval at 1.645 standard errors — see the crate's
    ``ThresholdRule::Pooled``).

    When some of the latest records name their ``batch``, the thresholds carry ``batches`` (``BatchCheck``): the
    precision of thresholds chosen on half of those records and counted on the other half, split by batch and by
    record, with the batches' size, correlation and design effect. It moves no threshold.

    ``threads`` caps the threads a similar-record lookup over many records is split among (``None``: as many as the
    machine offers, up to eight; ``1``: none). The choice is the same whatever it is.

    Experimental: ``uncounted_batches`` names batches (the records' ``batch``) that are replayed into memory like any
    other settlement but not counted — not asked about, so no threshold or promise rests on them. It is for history
    loaded in bulk from another system, whose records carry no settlement order worth asking about: the memory learns
    from it and the thresholds are chosen on the records settled since. It is where a record came from, not how it was
    settled, so ``counting`` is untouched and records of other batches settled the same way still count.

    ``key_optimism`` is the ``optimism`` of what :func:`select_key_fields` chose, when it picked the attribute's key
    attributes on these records: the key layer's promise is lowered by it when it is more than its own.
    """
    thresholds, lines = select_layers_json(
        _schema_json(schema),
        attribute,
        records,
        target_precision,
        minimum_answered,
        None if counting is None else list(counting),
        decisions,
        rule,
        threads,
        None if uncounted_batches is None else list(uncounted_batches),
        key_optimism,
    )
    out = (
        None
        if lines is None
        else [cast(DecisionRecord, json.loads(line)) for line in lines.splitlines()]
    )
    return cast(LayerThresholds, json.loads(thresholds)), out


def select_key_fields(
    schema: Schema,
    attribute: str,
    records: Records,
    target_precision: float = 0.8,
    minimum_answered: int = 10,
    counting: Iterable[str] | None = None,
    typed_longest: int = 0,
    uncounted_batches: Iterable[str] | None = None,
) -> KeyFieldsChoice:
    """Chooses the attributes that should key ``attribute`` in the settled key memory by replaying its key layer.

    Each attribute ``attribute`` rests on is tried alone, then the best are added one at a time while the key layer's gain over
    the target — (precision − target) × answers — grows. An attribute that happened to settle with one value for a while
    keys every later record that shares it; narrowing the key attributes keeps such an attribute from answering. Set the
    choice as the attribute's ``key_fields`` before choosing its thresholds with :func:`select_layers`. With
    ``typed_longest`` above zero the typed key thresholds that go with the choice come back too.

    Experimental: ``uncounted_batches`` names batches (the records' ``batch``) that are replayed into memory like any
    other settlement but not counted — not asked about, so no threshold or promise rests on them. It is for history
    loaded in bulk from another system, whose records carry no settlement order worth asking about: the memory learns
    from it and the thresholds are chosen on the records settled since. It is where a record came from, not how it was
    settled, so ``counting`` is untouched and records of other batches settled the same way still count.
    """
    return cast(
        KeyFieldsChoice,
        json.loads(
            select_key_fields_json(
                _schema_json(schema),
                attribute,
                records,
                target_precision,
                minimum_answered,
                None if counting is None else list(counting),
                typed_longest,
                None if uncounted_batches is None else list(uncounted_batches),
            )
        ),
    )


def select_coarse(
    schema: Schema,
    attribute: str,
    records: Records,
    target_precision: float = 0.8,
    minimum_answered: int = 10,
    counting: Iterable[str] | None = None,
    decisions: bool = True,
    threads: int | None = None,
    uncounted_batches: Iterable[str] | None = None,
) -> tuple[LayerThresholds, list[DecisionRecord] | None]:
    """Replays ``records`` and chooses the thresholds of ``attribute``'s coarse level.

    The coarse level answers with a class (``{"coarse": {"prefix": 2}}`` or a ``classes`` map) where the value layers
    did not answer at the attribute's thresholds — set the attribute's ``key_threshold`` and ``memory_threshold`` from
    :func:`select_layers` first. Returns the level's key and similar record replays and, unless ``decisions`` is false,
    the decision records with what the level made of each lookup (``coarse``). ``threads`` is as for
    :func:`select_layers`.

    Experimental: ``uncounted_batches`` names batches (the records' ``batch``) that are replayed into memory like any
    other settlement but not counted — not asked about, so no threshold or promise rests on them. It is for history
    loaded in bulk from another system, whose records carry no settlement order worth asking about: the memory learns
    from it and the thresholds are chosen on the records settled since. It is where a record came from, not how it was
    settled, so ``counting`` is untouched and records of other batches settled the same way still count.
    """
    thresholds, lines = select_coarse_json(
        _schema_json(schema),
        attribute,
        records,
        target_precision,
        minimum_answered,
        None if counting is None else list(counting),
        decisions,
        threads,
        None if uncounted_batches is None else list(uncounted_batches),
    )
    out = (
        None
        if lines is None
        else [cast(DecisionRecord, json.loads(line)) for line in lines.splitlines()]
    )
    return cast(LayerThresholds, json.loads(thresholds)), out


class ScoredDecision(TypedDict, total=False):
    """One decision a judge outside Gil made about a case a person later settled (experimental).

    ``id`` and ``settled_at`` (ticks, as a record's) order the decisions; ``score`` is the judge's own, higher meaning
    surer, left out or ``None`` when it gave no candidate; ``right`` is whether its best value was the settled one (required
    when there is a ``score``);
    ``weight`` (default 1) is how many decisions this one counts as, one over the draw probability for a checked case.
    """

    id: Required[str]
    settled_at: Required[int]
    score: float | None
    right: bool
    weight: float


def scored_decisions(records: Records, attribute: str) -> list[ScoredDecision]:
    """Experimental. The decisions a judge outside Gil made about ``attribute``, read from settled records.

    A record counts when the attribute was settled with the judge's answer in view (its ``sources`` entry is ``"Model"``),
    the record keeps the judge's ``scores`` entry for it and the value it suggested, and a person accepted it, corrected
    it or, not having seen it, settled the case again (a check). ``right`` is whether the suggested value is the settled
    one; a check counts as one over the probability it was drawn with. Pass the result to
    :func:`select_score_threshold`. A case the judge was asked and gave no candidate for leaves no trace in a record, so
    the answer rate that comes out is among the cases it answered, unless you add those as decisions without a ``score``.
    A record settled again under the same id appears once for each time it was written: pass the records that count.
    """
    return cast(
        list[ScoredDecision], json.loads(scored_decisions_json(records, attribute))
    )


def select_score_threshold(
    decisions: Iterable[ScoredDecision],
    target_precision: float = 0.8,
    minimum_answered: int = 10,
) -> ThresholdReplay:
    """Experimental. Chooses the threshold of a judge outside Gil from its scores and what people settled.

    The same ``chosen`` threshold, answer rate and promise a memory layer gets (:class:`ThresholdReplay`), from nothing
    but ``(score, right)`` in settlement order. Admit the judge's answers as trusted at or above ``chosen["threshold"]``
    and show ``chosen["promise"]`` beside them; ``chosen`` is ``None`` when no threshold stands. Only "higher is surer"
    is assumed of the score. It does not choose how often to check the judge or where to send what it will not answer.

    ``decisions`` is a list of :class:`ScoredDecision`; the order it arrives in does not matter, they are replayed by
    ``settled_at`` and then ``id``. A JSON string goes to :func:`select_score_threshold_json`.
    """
    if isinstance(decisions, str | bytes | bytearray | Mapping):
        raise TypeError(
            "decisions must be a list of ScoredDecision, not a "
            f"{type(decisions).__name__}; pass a JSON string to select_score_threshold_json instead"
        )
    rows = [_decision_row(decision, i) for i, decision in enumerate(decisions)]
    return cast(
        ThresholdReplay,
        json.loads(
            select_score_threshold_json(
                json.dumps(rows, allow_nan=False), target_precision, minimum_answered
            )
        ),
    )


class JudgedDecision(TypedDict, total=False):
    """One decision a judge outside Gil made about a case a person later settled, with the values themselves
    (experimental).

    As :class:`ScoredDecision`, but with the judge's best ``value`` (left out or ``None`` exactly when ``score`` is) and
    the ``settled`` one in place of ``right``, so that :func:`select_held_threshold` can tell an answer that missed a value
    to catch from one that was wrong otherwise.
    """

    id: Required[str]
    settled_at: Required[int]
    score: float | None
    value: str | None
    settled: Required[str]
    weight: float


class HeldReplay(TypedDict):
    """What :func:`select_held_threshold` chose (experimental): the ``chosen`` threshold that keeps the precision and the
    ceiling on misses (``None`` when either does not stand, or too few answers are left at it), the share of the values to
    catch ``missed`` at it and the share to promise (``miss_promise``, at most the ceiling), how many independent cases
    were settled with a value to catch (``effective_to_catch`` — a ceiling of 0.05 takes 52 of them with none missed), the
    lowest score that holds the ceiling (``miss_threshold``), and the choice for ``precision`` alone."""

    chosen: ThresholdChoice | None
    missed: float | None
    miss_promise: float | None
    effective_to_catch: float
    miss_threshold: float | None
    precision: ThresholdReplay


def held_decisions(
    schema: Schema, attribute: str, records: Records
) -> list[JudgedDecision]:
    """Experimental. The decisions a judge outside Gil made about ``attribute`` on records held back by a value to catch.

    The records are replayed in settlement order, and each is kept when a value in the attribute's ``must_catch`` had been
    settled under its keys before it — what ``answer["caught"]`` said then — and the judge's answer is known from it, as
    :func:`scored_decisions` reads it. Pass the result to :func:`select_held_threshold`.
    """
    return cast(
        list[JudgedDecision],
        json.loads(held_decisions_json(_schema_json(schema), attribute, records)),
    )


def select_held_threshold(
    must_catch: Iterable[str],
    decisions: Iterable[JudgedDecision],
    target_precision: float = 0.8,
    minimum_answered: int = 10,
    *,
    miss_ceiling: float,
) -> HeldReplay:
    """Experimental. Chooses the threshold of a judge outside Gil on records held back by a value to catch.

    The lowest score at which its answers keep ``target_precision`` and miss at most ``miss_ceiling`` of the values in
    ``must_catch``: a case settled with one of them and answered with a value that is none of them is a miss. Pass the
    decisions made on such records and no others (:func:`held_decisions` reads them from records). The ceiling is yours
    to set: how often a person settling the same cases misses is the share to compare it with.
    """
    for name, given in (("must_catch", must_catch), ("decisions", decisions)):
        if isinstance(given, str | bytes | bytearray | Mapping):
            raise TypeError(f"{name} must be a list, not a {type(given).__name__}")
    rows = [_decision_row(d, i, judged=True) for i, d in enumerate(decisions)]
    return cast(
        HeldReplay,
        json.loads(
            select_held_threshold_json(
                list(must_catch),
                json.dumps(rows, allow_nan=False),
                target_precision,
                minimum_answered,
                miss_ceiling,
            )
        ),
    )


def _plain(value: object) -> object:
    """A numpy scalar (``float32``, ``int64``, ``bool_``) or 0-d array as the Python value it holds; anything else as it is."""
    item = getattr(value, "item", None)
    if callable(item) and getattr(value, "ndim", None) == 0:
        return item()
    return value


def _decision_row(
    decision: object, index: int, judged: bool = False
) -> dict[str, object]:
    """One decision as plain JSON values, or the error that names it: numpy scalars unwrapped, a score that is not a
    finite number refused with the decision's id (the core refuses it too, but without saying which one)."""
    if not isinstance(decision, Mapping):
        raise TypeError(
            f"decision {index} must be a {'JudgedDecision' if judged else 'ScoredDecision'} dict, "
            f"not a {type(decision).__name__}"
        )
    row = {key: _plain(value) for key, value in decision.items()}
    name = repr(row.get("id", index))
    if not judged and row.get("score") is not None and "right" not in row:
        raise ValueError(
            f"decision {name}: right is missing; say whether the judge's best value was the settled one "
            "(True or False) — leaving it out would count the decision as wrong"
        )
    for key, kinds in _DECISION_FIELDS.items():
        value = row.get(key)
        if value is None:
            continue
        # a bool is an int in Python, but only `right` may be one
        if not isinstance(value, kinds) or (
            kinds is not bool and isinstance(value, bool)
        ):
            raise TypeError(
                f"decision {name}: {key} is a {type(value).__name__}, expected "
                f"{_DECISION_KINDS[key]}; convert it before passing it in (float(), bool(), int())"
            )
        if isinstance(value, float) and not math.isfinite(value):
            hint = (
                "; leave score out (or None) when the judge gave no candidate"
                if key == "score"
                else ""
            )
            raise ValueError(f"decision {name}: {key} is {value}, not finite{hint}")
    return row


_DECISION_FIELDS: dict[str, type | tuple[type, ...]] = {
    "id": str,
    "settled_at": int,
    "score": (int, float),
    "right": bool,
    "value": str,
    "settled": str,
    "weight": (int, float),
}
_DECISION_KINDS = {
    "id": "a string",
    "settled_at": "a whole number (ticks, as a record's — only the order matters)",
    "score": "a number",
    "value": "str",
    "settled": "str",
    "right": "True or False",
    "value": "a string",
    "settled": "a string",
    "weight": "a number",
}


def select_key_concentrations(
    schema: Schema, attribute: str, records: Records
) -> dict[str, float]:
    """Chooses, for each attribute that keys ``attribute``, how readily its keys are believed after only a few settlements.

    A key attribute whose keys point at one record's value (a reference number, an outlet) is believed after one or two
    settlements; a broad one only after many. Set the result as the attribute's ``key_concentrations``. Attributes whose keys
    were never seen again are left out; an attribute that takes several values gets none.
    """
    return cast(
        dict[str, float],
        json.loads(select_key_concentrations_json(_schema_json(schema), attribute, records)),
    )


class Candidate(TypedDict):
    """A value offered for an attribute: its score on its layer's scale, the layer (``source``), what backs it — ``{"key":
    {"attribute", "value", "record"}}`` (``record``, when present, the settled record that settled the value under that
    key last), ``{"record": {"id", "similarity"}}`` or ``None`` — and whether the layer trusts it."""

    value: str
    score: float
    source: str
    evidence: dict[str, Any] | None
    trusted: bool


class Answer(TypedDict):
    """One attribute's answer: its candidates, whether the first is trusted (``answered``), the layer of the first, the
    coarse class offered when no layer answered the value, the attribute's policy, whether a value to catch
    (``must_catch``) settled under the record's keys holds it back (``caught``), and — when neither memory had evidence, or
    the record is held back and the attribute has ``ask_when_caught`` — the (attribute, value) pairs an external judgement
    would read.

    The candidates are ordered by layer priority, not by score: the values the key and similar-record layers trust come
    first, then what an external judgement offered, then the values those layers do not trust. A score is on its own
    layer's scale, so scores of different candidates are not comparable. When ``answered`` is false, ``candidates[0]``
    is a layer's fallback value, not a suggestion. ``source`` is ``None`` when no layer had a candidate at all."""

    attribute: str
    answered: bool
    candidates: list[Candidate]
    source: str | None
    coarse: Candidate | None
    policy: str
    caught: bool
    needs_external: list[tuple[str, str]] | None


class ExternalCandidate(TypedDict):
    """A value an external judgement (the host's model) ranked: its probability and whether the judgement trusts it."""

    value: str
    probability: float
    trusted: bool


def _read_answer(found: dict[str, Any]) -> Answer:
    """An answer as the core writes it, with ``source`` ``None`` when no layer had a candidate (the core's name for that is
    ``"None"``, which would be a true string in an ``if answer["source"]:``)."""
    if found.get("source") == "None":
        found["source"] = None
    return cast(Answer, found)


def _read_answers(text: str) -> list[Answer]:
    return [_read_answer(found) for found in json.loads(text)]


class Decider:
    """The memories that answer: the settled key memory and, unless ``similar_records`` is false, the lexical similar
    record memory, holding ``records`` (settled records of ``schema``, in settlement order). ``threads`` caps the
    threads one similar-record lookup over a large memory is split among (``None``: as many as the machine offers, up
    to eight; ``1``: none); answers are the same whatever it is."""

    __slots__ = ("_inner",)

    def __init__(
        self,
        schema: Schema,
        records: Records | None = None,
        similar_records: bool = True,
        threads: int | None = None,
    ) -> None:
        self._inner = _Decider(_schema_json(schema), records, similar_records, threads)

    def put(self, schema: Schema, records: Records) -> None:
        """Puts ``records`` — settled later than those the memories hold, in settlement order — into the memories."""
        self._inner.put(_schema_json(schema), records)

    def remove(self, schema: Schema, record_id: str) -> None:
        """Takes record ``record_id`` out of the memories — a record the host deleted; nothing happens when they do not
        hold it. The key memory is then as if the record had never been put, and the similar record memory never offers
        it again."""
        self._inner.remove(_schema_json(schema), record_id)

    def answer(
        self,
        schema: Schema,
        id: str,
        attribute: str,
        values: Mapping[str, str],
        sets: Mapping[str, Iterable[str]] | None = None,
    ) -> Answer:
        """The answer for one open decided attribute of record ``id`` from the ``values`` (and ``sets``) given, writing
        nothing to memory. The saved version of the record, if the memories hold one, is not evidence for itself."""
        return _read_answer(json.loads(self._answer(schema, id, attribute, values, sets, False)))

    def answer_with_decision(
        self,
        schema: Schema,
        id: str,
        attribute: str,
        values: Mapping[str, str],
        sets: Mapping[str, Iterable[str]] | None = None,
    ) -> tuple[Answer, DecisionRecord]:
        """As :meth:`answer`, with the lookup's decision record — what the key layer and the similar record layer found
        whatever the thresholds, and what was answered — for a host that keeps them to recount its thresholds later."""
        found = json.loads(self._answer(schema, id, attribute, values, sets, True))
        record = found.pop("decision")
        return _read_answer(found), cast(DecisionRecord, record)

    def _answer(
        self,
        schema: Schema,
        id: str,
        attribute: str,
        values: Mapping[str, str],
        sets: Mapping[str, Iterable[str]] | None,
        decisions: bool,
    ) -> str:
        return self._inner.answer(
            _schema_json(schema),
            id,
            attribute,
            json.dumps(dict(values), ensure_ascii=False),
            None if sets is None else json.dumps({k: list(v) for k, v in sets.items()}, ensure_ascii=False),
            decisions,
        )


class AskAdvice(TypedDict):
    """Whether to ask a person for one attribute of an open record: what asking it has gained per character typed in
    records whose answer showed the same coarse class, whether it is worth asking within the budget, and the gain per
    character asking must reach now (``None`` before anything is learned)."""

    attribute: str
    gain: float
    ask: bool
    threshold: float | None


class AskPlanner:
    """Which observed attribute to ask a person for first, so that ``attribute`` (decided, one value) gets answered.
    Experimental, as in the .NET library.

    It learns from settled records, in the order they were settled, what asking each of the ``askable`` observed
    attributes gained per character typed — the answer without the attribute against the answer with it, where no layer
    answered without it — and advises an open record's missing attributes by that gain, marking those worth asking within
    ``budget``, the share (above 0, at most 1) of the typing asking every time would take::

        planner = gil.AskPlanner(schema, "team", ["product", "channel"], budget=0.3)
        for record in settled:                      # in settlement order
            decider.put(schema, gil.records([record]))
            planner.learn(decider, record)
        answer = decider.answer(schema, "t9", "team", values)
        advice = planner.advise(answer, values)     # the open attributes, highest gain first
    """

    __slots__ = ("_inner",)

    def __init__(
        self, schema: Schema, attribute: str, askable: Iterable[str], budget: float
    ) -> None:
        self._inner = _AskPlanner(_schema_json(schema), attribute, list(askable), budget)

    def learn(self, decider: Decider, record: dict[str, Any]) -> None:
        """Learns from a settled record. ``decider``'s memories may hold it, but none settled after it."""
        self._inner.learn(_decider_inner(decider), json.dumps(record, ensure_ascii=False))

    def advise(self, answer: Answer, values: Mapping[str, str]) -> list[AskAdvice]:
        """Advice for an open record: every askable attribute it has no value for, by gain per character, highest first
        (in the order given where gains tie), each marked whether to ask."""
        return cast(
            list[AskAdvice],
            json.loads(
                self._inner.advise(
                    json.dumps(answer, ensure_ascii=False),
                    json.dumps(dict(values), ensure_ascii=False),
                )
            ),
        )


_EPOCH = datetime(1970, 1, 1, tzinfo=UTC)
_TIME_TEXT = re.compile(
    r"(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,7}))?(?:(Z)|([+-])(\d{2}):(\d{2}))"
)


def _ticks(time: int | str | datetime) -> int:
    """A time as the 100-nanosecond ticks since the Unix epoch, UTC, the core counts in: ticks as they are, a record
    line's time text (``yyyy-MM-ddTHH:mm:ss[.fffffff](Z|±HH:MM)``, RFC 3339 with the fraction in up to seven digits —
    what ``datetime.isoformat()`` writes) or a ``datetime`` with a zone. A ``datetime`` without a zone names no instant,
    so it is refused rather than read as local time."""
    if isinstance(time, bool):
        raise TypeError("a time is ticks, a time text or a datetime, not a bool")
    if isinstance(time, int):
        return time
    if isinstance(time, str):
        found = _TIME_TEXT.fullmatch(time)
        invalid = ValueError(
            f"time '{time}' is neither ticks nor a time yyyy-MM-ddTHH:mm:ss[.fffffff](Z|±HH:MM)"
        )
        if found is None:
            raise invalid
        year, month, day, hour, minute, second = (int(found[i]) for i in range(1, 7))
        fraction = int(found[7].ljust(7, "0")) if found[7] else 0
        if found[8]:  # Z
            offset = timedelta()
        else:
            offset = timedelta(hours=int(found[10]), minutes=int(found[11]))
            # The farthest a zone is from UTC, as the core reads it.
            if int(found[11]) > 59 or offset > timedelta(hours=14):
                raise invalid
            offset = -offset if found[9] == "-" else offset
        try:
            moment = datetime(
                year, month, day, hour, minute, second, tzinfo=timezone(offset)
            )
        except ValueError as error:
            raise ValueError(f"time '{time}': {error}") from error
        return ((moment - _EPOCH) // timedelta(seconds=1)) * 10_000_000 + fraction
    if isinstance(time, datetime):
        if time.tzinfo is None or time.utcoffset() is None:
            raise ValueError(
                "a datetime without a time zone names no instant; give it one (tzinfo=timezone.utc)"
            )
        return ((time - _EPOCH) // timedelta(microseconds=1)) * 10
    raise TypeError(
        f"a time is ticks, a time text or a datetime, not a {type(time).__name__}"
    )


class OpenRecord:
    """One record of a schema while its values arrive. Each change puts the record into the decider's memory again and
    returns the answers it changes. A time is 100-nanosecond ticks since the Unix epoch (UTC), a record line's time text
    (``yyyy-MM-ddTHH:mm:ss[.fffffff](Z|±HH:MM)``) or a ``datetime`` with a time zone.

    ``settle`` takes the settlement kind by name — ``Accept``, ``Correct``, ``Enter``, ``Fill``, ``Restore``, ``Set``,
    ``Check`` (with ``probability``), ``Reject``, ``Revert``, ``AcceptOther`` / ``CorrectOther`` for a value kept or
    changed over a suggestion that was not the decider's, and ``Picked`` for a decision picked by a rule rather than
    drawn and settled without the answer in view (learned, never counted) — with the ``value`` (or, for an attribute that takes several,
    ``values``) it settles. A call the core refuses (an attribute that is not open, a value where a set belongs) raises
    ``ValueError``.
    """

    __slots__ = ("_inner",)

    def __init__(
        self,
        schema: Schema,
        id: str,
        settled_at: int | str | datetime,
        batch: str | None = None,
    ) -> None:
        """Experimental: ``batch`` names the batch the record is one of — records settled together, several at once
        from one source. It goes on the record :meth:`snapshot` gives, which the batch check and ``uncounted_batches``
        read; it changes no answer."""
        self._inner = _OpenRecord(_schema_json(schema), id, _ticks(settled_at), batch)

    @classmethod
    def reopen(cls, schema: Schema, saved: dict[str, Any]) -> OpenRecord:
        """A saved record — as :meth:`snapshot` gave it — reopened as it was left."""
        record = cls.__new__(cls)
        record._inner = _OpenRecord.reopen(
            _schema_json(schema), json.dumps(saved, ensure_ascii=False)
        )
        return record

    @property
    def id(self) -> str:
        return self._inner.id

    @property
    def batch(self) -> str | None:
        """Experimental. The batch the record names, if any."""
        return self._inner.batch

    def observe(
        self, decider: Decider, attribute: str, value: str | None
    ) -> list[Answer]:
        """Sets (or with ``None`` clears) an observed attribute's value."""
        return _read_answers(self._inner.observe(_decider_inner(decider), attribute, value))

    def settle(
        self,
        decider: Decider,
        attribute: str,
        kind: str,
        now: int | str | datetime,
        value: str | None = None,
        values: Iterable[str] | None = None,
        probability: float | None = None,
        shown: Answer | None = None,
        promise: float | None = None,
        suggested: str | None = None,
        promise_carried: bool = False,
    ) -> list[Answer]:
        """Settles a decided attribute at ``now``. What was in view goes on the record: ``shown``, the decider's answer,
        when it answered — its first candidate and its ``source`` — with ``promise``, the precision promised for its
        layer (:func:`promise_of`), and ``promise_carried`` when that promise was measured on records kept in another
        store (a tuning whose :func:`tuning_stale_carried` the host asks) — the record keeps which, and :func:`usage`
        counts the two apart; or ``suggested``, a value that was not the decider's."""
        in_view: dict[str, Any] | None = None
        if shown is not None and shown["answered"]:
            in_view = {"value": shown["candidates"][0]["value"], "source": shown["source"]}
            if promise is not None:
                in_view["promise"] = promise
                if promise_carried:
                    in_view["carried"] = True
            elif promise_carried:
                raise ValueError("a carried promise is a promise: pass promise= with promise_carried=True")
        elif suggested is not None:
            in_view = {"value": suggested}
        return _read_answers(
            self._inner.settle(
                _decider_inner(decider),
                attribute,
                kind,
                _ticks(now),
                value,
                None if values is None else list(values),
                probability,
                None if in_view is None else json.dumps(in_view, ensure_ascii=False),
            )
        )

    def answer(self, decider: Decider) -> list[Answer]:
        """Answers for every open decided attribute."""
        return _read_answers(self._inner.answer(_decider_inner(decider)))

    def answer_with_decisions(self, decider: Decider) -> list[tuple[Answer, DecisionRecord]]:
        """As :meth:`answer`, each with its lookup's decision record — what the key layer and the similar record layer
        found whatever the thresholds, and what was answered — for a host that keeps them to recount its thresholds
        later."""
        found = json.loads(self._inner.answer(_decider_inner(decider), True))
        return [(_read_answer(a), cast(DecisionRecord, a.pop("decision"))) for a in found]

    def answer_partial(
        self, decider: Decider, attribute: str, partial: str | None = None
    ) -> Answer:
        """The answer for one open decided attribute alone — with ``partial``, the text typed into it so far."""
        return _read_answer(
            json.loads(self._inner.answer_partial(_decider_inner(decider), attribute, partial))
        )

    def offer_external(
        self, decider: Decider, attribute: str, ranked: Iterable[ExternalCandidate]
    ) -> Answer:
        """The answer for an open decided attribute with an external judgement's ranked values in it — what the host's
        model made of the evidence an earlier answer asked for (``needs_external``)."""
        return _read_answer(
            json.loads(
                self._inner.offer_external(
                    _decider_inner(decider),
                    attribute,
                    json.dumps(list(ranked), ensure_ascii=False),
                )
            )
        )

    def snapshot(self) -> dict[str, Any]:
        """The record as it stands, to save: in the form :func:`records` and :meth:`reopen` read."""
        return cast(dict[str, Any], json.loads(self._inner.snapshot()))


class KeeperChoice(TypedDict, total=False):
    """A keeper's choice: the tuning with its promises (the core's ``Tuning``), each attribute's thresholds with how they
    did on the replay, its coarse level's for an attribute that has one, and — from :meth:`Keeper.rechoose` when asked
    for — the decision records of the records replayed that time."""

    tuning: dict[str, Any]
    chosen: dict[str, LayerThresholds]
    coarse: dict[str, LayerThresholds]
    decisions: list[DecisionRecord]


class Keeper:
    """The promise-keeping loop as one object: settled records go in once, the decider learns them, and the thresholds
    are chosen again when they are stale — on a replay carried on from where the last choice left it, not from the
    start.

    It holds the records and, for each decided attribute of ``schema`` that takes one value, the replay as it stands.
    :meth:`settle` puts records into the decider and into the next choice, :meth:`stale` says when the choice no longer
    stands, and :meth:`rechoose` replays only the records settled since and chooses again — the same thresholds, to the
    bit, as :func:`select_layers` on all the records. An attribute with a coarse level has the level's thresholds chosen
    on the same replay, after its value layers' — as :func:`select_coarse` with the value thresholds just chosen. Answer with the decider and :attr:`schema`; an answer's promise is
    ``promise_of(keeper.tuning, attribute, answer["source"])``. Give it the same decider every time. The choosing
    arguments are :func:`select_layers`'. Nothing is stored outside the process.

    Experimental: ``uncounted_batches`` is as for :func:`select_layers` — set it before the first record goes in; a keeper
    does not go back over records it has replayed.

    Experimental: with ``watch_realized``, :meth:`stale` also says when the answers stopped keeping the promise —
    ``{"realized": {"attribute": ..., "right": ..., "judged": 100}}`` once fewer of an attribute's last 100 answers
    whose rightness came back (accepted, corrected, or checked against the answer in view) were right than the target
    less 0.15. It needs the settlement kinds; records settled with none, or filled by the host, leave it silent.
    Choosing again does not mend a revision of the code lists; a keeper started on the new edition's records does.
    """

    __slots__ = ("_inner",)

    def __init__(
        self,
        schema: Schema,
        target_precision: float = 0.8,
        minimum_answered: int = 10,
        counting: Iterable[str] | None = None,
        rule: Literal["every_band", "pooled"] = "every_band",
        threads: int | None = None,
        watch_realized: bool = False,
        uncounted_batches: Iterable[str] | None = None,
    ) -> None:
        self._inner = _Keeper(
            _schema_json(schema),
            target_precision,
            minimum_answered,
            None if counting is None else list(counting),
            rule,
            threads,
            watch_realized,
            None if uncounted_batches is None else list(uncounted_batches),
        )

    def settle(self, decider: Decider, records: Records) -> None:
        """Puts ``records`` into ``decider`` and into the next choice. Records may come in any order. One settled before
        the last a replay has gone through has the next choice go on from where the records before it ended: the first
        time it happens the keeper replays from the start and keeps checkpoints on the way, and from then on a late
        record costs the replay of the records settled after it. The choice is the same either way."""
        self._inner.settle(_decider_inner(decider), records)

    def remove(self, decider: Decider, record_id: str) -> None:
        """Takes record ``record_id``, which the host deleted, out of ``decider`` and out of the records; the next
        choice goes on from where the records before it ended, as for a record settled out of order (see ``settle``).
        The choice is the same as without the record, but the decider's similar record scores can differ slightly from
        those of a decider that never held it."""
        self._inner.remove(_decider_inner(decider), record_id)

    def stale(self) -> dict[str, Any] | str | None:
        """Why the last choice no longer stands — ``{"settled": {"chosen": ..., "now": ...}}`` once a tenth more or fewer
        records are counted (:attr:`counted`: those outside ``uncounted_batches``), and before it, with ``watch_realized``, ``{"realized": ...}`` for the first attribute whose
        answers stopped keeping the promise — or ``None`` while it does."""
        text = self._inner.stale()
        return None if text is None else cast(dict[str, Any] | str, json.loads(text))

    @property
    def settled(self) -> int:
        """How many records were settled, a record settled again counting again."""
        return self._inner.settled()

    @property
    def counted(self) -> int:
        """How many of :attr:`settled` the choice counts — those outside ``uncounted_batches`` — and what :meth:`stale`
        counts a tenth of; with no uncounted batch it is :attr:`settled`. Experimental, as ``uncounted_batches``."""
        return self._inner.counted()

    def rechoose(self, decisions: bool = False) -> KeeperChoice:
        """Chooses every attribute's thresholds again on all the records settled — replaying only those settled since
        the last choice where it can — puts them on :attr:`schema` and captures :attr:`tuning` with their promises."""
        text, lines = self._inner.rechoose(decisions)
        choice = cast(KeeperChoice, json.loads(text))
        if lines is not None:
            choice["decisions"] = [
                cast(DecisionRecord, json.loads(line)) for line in lines.splitlines()
            ]
        return choice

    def state(self) -> KeeperChoice:
        """The choice as it stands; ``chosen`` is empty before the first :meth:`rechoose`."""
        return cast(KeeperChoice, json.loads(self._inner.state()))

    @property
    def schema(self) -> Schema:
        """The schema as chosen: the one given, with the thresholds the last :meth:`rechoose` put on it."""
        return Schema(self._inner.schema_json())

    @property
    def tuning(self) -> dict[str, Any]:
        """The last choice as a tuning, with each attribute's promises."""
        return self.state()["tuning"]


class Settled(TypedDict):
    """What a choice rests on, in numbers: how many ``records`` it counts and how many settlements of each attribute
    (``attributes``; one not named is not known, which is not the same as 0)."""

    records: int
    attributes: NotRequired[dict[str, int]]


def count_settled(
    schema: Schema,
    records: Records,
    counting: Iterable[str] | None = None,
    uncounted_batches: Iterable[str] | None = None,
) -> Settled:
    """What a choice asked with ``counting`` and ``uncounted_batches`` (as for :func:`select_layers`) counts of
    ``records``, as the replays count it: the records outside the batches left out and, of each decided attribute that
    takes one value, the settlements of a kind that counts. Give it to :func:`capture_tuning` and :func:`tuning_stale`:
    an attribute whose settlements changed while the records stayed as many — its values handed over again as ``Fill``
    when its meaning changed, or the attribute passed from people to an import — is then a reason to choose again."""
    return cast(
        Settled,
        json.loads(
            settled_count_json(
                _schema_json(schema),
                records,
                None if counting is None else list(counting),
                None if uncounted_batches is None else list(uncounted_batches),
            )
        ),
    )


def _settled_json(settled: int | Settled) -> str:
    return json.dumps({"records": settled} if isinstance(settled, int) else settled)


def capture_tuning(
    schema: Schema,
    settled: int | Settled,
    target_precision: float,
    minimum_answered: int = 10,
    counting: Iterable[str] | None = None,
    rule: Literal["every_band", "pooled"] = "every_band",
    uncounted_batches: Iterable[str] | None = None,
) -> dict[str, Any]:
    """The chosen settings of ``schema``'s decided attributes as they now stand, chosen on ``settled`` —
    :func:`count_settled` of the records, or their number alone, ``len(records)``, which judges no attribute apart — for ``target_precision``: the core's ``Tuning``. Add each layer
    replay's promises with :func:`record_promise`. Give ``minimum_answered``, ``counting``, ``rule`` and
    ``uncounted_batches`` as the replays that chose the thresholds were given them (:func:`select_layers`): the tuning
    records what the choice was asked with, and :func:`tuning_stale` says when it no longer is. Its ``"schema"`` and
    ``"choice"`` are fingerprints, 16 hexadecimal digits as text: keep them whole and compare them for equality only."""
    return cast(
        dict[str, Any],
        json.loads(
            tuning_capture_json(
                _schema_json(schema),
                _settled_json(settled),
                target_precision,
                minimum_answered,
                None if counting is None else list(counting),
                rule,
                None if uncounted_batches is None else list(uncounted_batches),
            )
        ),
    )


def record_promise(
    tuning: dict[str, Any], attribute: str, layers: LayerThresholds
) -> dict[str, Any]:
    """``tuning`` with what ``attribute``'s chosen key and memory thresholds promised (from :func:`select_layers`)."""
    return cast(
        dict[str, Any],
        json.loads(
            tuning_promise_json(json.dumps(tuning), attribute, json.dumps(layers))
        ),
    )


def promise_of(tuning: dict[str, Any], attribute: str, source: str | None) -> float | None:
    """What the layer an answer came from promised for ``attribute``: the key layer's promise for an answer whose
    ``source`` is ``"KeyMemory"``, the similar record layer's for ``"SimilarRecord"``; ``None`` for no answer, an
    outside judgement, an attribute the tuning does not name, or a promise it did not record (:func:`record_promise`).
    It reads the value's layers only: a coarse class offered instead (the answer's ``coarse``) names the layer that backs
    the class, and its promise is :func:`coarse_promise_of`'s.

    Ask it about an answer that is ``answered``. An unanswered lookup still carries the ``source`` of its best candidate,
    and this returns that layer's promise — which the layer did not make for this answer, since it did not trust it."""
    field = {"KeyMemory": "key_promise", "SimilarRecord": "memory_promise"}.get(source or "")
    tuned = next(
        (a for a in tuning["attributes"] if a["attribute"] == attribute), None
    )
    return None if field is None or tuned is None else tuned.get(field)


def record_coarse_promise(
    tuning: dict[str, Any], attribute: str, layers: LayerThresholds
) -> dict[str, Any]:
    """``tuning`` with what ``attribute``'s coarse level's chosen thresholds promised (from :func:`select_coarse`)."""
    return cast(
        dict[str, Any],
        json.loads(
            tuning_promise_json(
                json.dumps(tuning), attribute, json.dumps(layers), coarse=True
            )
        ),
    )


def coarse_promise_of(
    tuning: dict[str, Any], attribute: str, source: str | None
) -> float | None:
    """What the coarse level promised for a class it offered for ``attribute``, by the layer that backs the class (the
    coarse candidate's ``source``): the level's key promise for ``"KeyMemory"``, its memory promise for
    ``"SimilarRecord"``; ``None`` as for :func:`promise_of` (:func:`record_coarse_promise` records them). A class offered
    as a guess — not trusted — was not promised anything."""
    field = {"KeyMemory": "coarse_key_promise", "SimilarRecord": "coarse_memory_promise"}.get(
        source or ""
    )
    tuned = next(
        (a for a in tuning["attributes"] if a["attribute"] == attribute), None
    )
    return None if field is None or tuned is None else tuned.get(field)


def apply_tuning(tuning: dict[str, Any], schema: Schema) -> Schema:
    """``schema`` with the tuning's chosen settings put back on its attributes of the same names; raises ``ValueError``
    when the result breaks a schema rule — a tuning chosen for another schema may name key attributes this one does not
    have."""
    return Schema(tuning_apply_json(json.dumps(tuning), _schema_json(schema)))


def tuning_stale(
    tuning: dict[str, Any],
    schema: Schema,
    settled: int | Settled,
    target_precision: float,
    minimum_answered: int = 10,
    counting: Iterable[str] | None = None,
    rule: Literal["every_band", "pooled"] = "every_band",
    uncounted_batches: Iterable[str] | None = None,
) -> dict[str, Any] | str | None:
    """Why the tuning no longer stands for ``schema`` now that ``settled`` (:func:`count_settled`, or the
    number of records alone) is settled, were it
    chosen now for ``target_precision``, ``minimum_answered``, ``counting``, ``rule`` and ``uncounted_batches`` (as for
    :func:`capture_tuning`) — ``{"version": {"chosen": ...}}``, ``"schema"``, ``"choice"`` (what it was asked with
    changed, or the tuning did not record it), ``{"settled": {"chosen": ..., "now": ...}}`` (the records grew or shrank by
    a tenth) or ``{"attribute_settled": {"attribute": ..., "chosen": ..., "now": ...}}`` (one attribute's counted
    settlements did; judged only where both the tuning and ``settled`` know them) — or ``None`` while it does. A tuning chosen on records kept elsewhere is asked with :func:`tuning_stale_carried` instead."""
    text = tuning_stale_json(
        json.dumps(tuning),
        _schema_json(schema),
        _settled_json(settled),
        target_precision,
        minimum_answered,
        None if counting is None else list(counting),
        rule,
        None if uncounted_batches is None else list(uncounted_batches),
    )
    return None if text is None else cast(dict[str, Any] | str, json.loads(text))


def tuning_stale_carried(tuning: dict[str, Any], schema: Schema) -> dict[str, Any] | str | None:
    """Why a tuning **carried from elsewhere** — thresholds chosen on records kept in another store, which cannot be
    chosen again here — no longer stands for ``schema``: ``{"scale": {"chosen": ..., "now": ...}}`` (the score scale
    changed; ``chosen`` 0 is a tuning that did not record one) or ``"schema"`` (a setting the choice rests on changed).
    ``None`` while it does. Another version of this package, or a different number of settled records here, is no
    reason, and neither is what it was asked with — :func:`tuning_stale` says those for a tuning chosen on this store's own
    records."""
    text = tuning_stale_carried_json(json.dumps(tuning), _schema_json(schema))
    return None if text is None else cast(dict[str, Any] | str, json.loads(text))


class PromiseDisplay(TypedDict):
    """How the answers shown under one promise-display draw were settled, with the promise displayed and without it."""

    probability: float
    shown_accepted: int
    shown_corrected: int
    hidden_accepted: int
    hidden_corrected: int


class AttributeUsage(TypedDict):
    """One attribute's usage counts, without content. ``first_checks`` (and ``first_checks_right``) count the checks
    that were a decision's first settlement — the answer kept from view, unweighted; ``audits`` the checks after it (the
    same id settled again, later); ``first_checks_without_answer`` the first checks with no answer kept, which should
    stay 0; ``promise_display`` the answers accepted or corrected by their promise-display draw, one entry per draw
    probability; ``picked`` the settlements of decisions picked by a rule rather than drawn (``Picked`` — a decision,
    not answered, out of the precision), ``picked_judged`` those whose record keeps the answer and ``picked_right`` those
    of them that agreed with it."""

    decisions: int
    answered: int
    accepted: int
    corrected: int
    rejected: int
    filled: int
    checked: int
    checked_right: int
    entered: int
    entered_over_answer: int
    accepted_other: int
    corrected_other: int
    promised: int
    promise_sum: float
    carried_promised: int
    carried_promise_sum: float
    carried_right_weight: float
    carried_judged_weight: float
    right_weight: float
    judged_weight: float
    first_checks: int
    first_checks_right: int
    first_checks_without_answer: int
    audits: int
    promise_display: list[PromiseDisplay]
    picked: int
    picked_judged: int
    picked_right: int


def stale_realized(
    schema: Schema, attribute: str, records: Records, target_precision: float = 0.8
) -> dict[str, Any] | None:
    """Experimental. Whether ``attribute``'s answers stopped keeping the promise, from settled records and the target alone:
    what a :class:`Keeper` made with ``watch_realized=True`` says, for an application that chooses its thresholds without
    one.

    ``{"realized": {"attribute": ..., "right": ..., "judged": 100}}`` when, of the last 100 answers whose rightness came
    back, fewer were right than ``target_precision`` less 0.15; ``None`` while they were not, or are fewer. The records may
    come in any order: the last answers are those settled last. Every record given is judged, so leave out those whose
    answers the promise does not cover; ask for each attribute in turn."""
    text = stale_realized_json(_schema_json(schema), attribute, records, target_precision)
    return None if text is None else cast(dict[str, Any], json.loads(text))


class RealizedValue(TypedDict):
    """Experimental. How the last answers to the records settled as one value came back (:func:`realized_values`)."""

    value: str
    right: int
    judged: int
    unjudged: int
    given_instead: NotRequired[str]
    before: int
    since: int


def realized_values(schema: Schema, attribute: str, records: Records) -> list[RealizedValue]:
    """Experimental. How ``attribute``'s answers came back, value by settled value, in value order. A promise is an average
    over an attribute's values, and the records settled as one of them can be answered wrongly nearly every time while the
    average holds — a value that has just come into use most of all, for the memory still answers its records with the
    values used before it.

    Each entry gives ``right`` of the last ``judged`` answers (at most 30) to records settled as ``value``,
    ``given_instead`` — the answer most often given in its place, absent when none was —, and how many records were settled
    ``before`` the first settled as it and ``since``, itself among them. Rightness is read as :func:`stale_realized` reads
    it, from the record's ``settlements``: a record that keeps an answer in ``suggested`` but names no settlement kind for
    it, or one that does not tell, is counted in ``unjudged`` and says nothing about the value. Values none of whose
    records keeps an answer are left out. A low share alone does not say that something changed: an
    attribute's rare values are often answered with its common ones all along."""
    return cast(list[RealizedValue], json.loads(realized_values_json(_schema_json(schema), attribute, records)))


def usage(schema: Schema, records: Records) -> dict[str, AttributeUsage]:
    """The usage counts of the decisions ``records`` settled on ``schema``, by attribute. A record keeps what was in view when it was
    settled — ``suggested``, ``sources`` and ``promises`` — beside how each attribute was settled; an attribute counts as
    answered when its record names the layer the answer came from, or was accepted or corrected, and as turned down when
    the answer was in view and nothing was settled. The realized precision is ``right_weight / judged_weight``; it
    should be read against ``promise_sum / promised``. The answers whose promise was measured on records kept in another
    store (``promise_carried`` at settling) are counted again apart — ``carried_promised``, ``carried_promise_sum``,
    ``carried_right_weight`` and ``carried_judged_weight`` — so what was measured on this store's own records is the
    whole less these.

    A check was right when the answer kept from view was settled or, where the answer was a coarse level's class, a value
    of that class; ``schema`` says which class a value is of. An attribute it does not have is counted as one with no
    coarse level."""
    return cast(dict[str, AttributeUsage], json.loads(usage_json(_schema_json(schema), records)))
