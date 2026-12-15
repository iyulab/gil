"""An open record, a tuning and the usage counts, through Python: the answers, settlements and snapshot are the core's."""

from __future__ import annotations

import json

import gil
import pytest

MINUTE = 60 * 10_000_000

SCHEMA = gil.Schema.from_dict(
    {
        "name": "ticket",
        "attributes": [
            {"name": "component", "role": "observed"},
            {"name": "summary", "role": "observed"},
            {"name": "team", "role": "decided", "key_threshold": 0.1},
        ],
    }
)


def settled() -> gil.Records:
    return gil.records(
        {
            "id": f"t{i}",
            "settled_at": i * MINUTE,
            "values": {"component": "vpn", "summary": f"drop {i}", "team": "network"},
            "settlements": {"team": "Enter"},
        }
        for i in range(1, 4)
    )


def test_an_observed_value_brings_an_answer_with_its_key() -> None:
    decider = gil.Decider(SCHEMA, settled())
    record = gil.OpenRecord(SCHEMA, "t9", 9 * MINUTE)
    assert record.id == "t9"
    (team,) = record.observe(decider, "component", "vpn")
    assert team["attribute"] == "team"
    assert team["policy"] == "suggest"
    first = team["candidates"][0]
    assert (first["value"], first["source"]) == ("network", "KeyMemory")
    assert first["evidence"] == {"key": {"attribute": "component", "value": "vpn", "record": "t3"}}
    assert team["answered"] == first["trusted"]
    assert (
        record.answer_partial(decider, "team", "net")["candidates"][0]["value"]
        == "network"
    )
    assert record.answer_partial(decider, "team", "sec")["candidates"] == []


def test_a_settlement_is_kept_in_the_snapshot_and_reopens() -> None:
    decider = gil.Decider(SCHEMA, settled())
    record = gil.OpenRecord(SCHEMA, "t9", 9 * MINUTE)
    record.observe(decider, "component", "vpn")
    after = record.settle(decider, "team", "AcceptOther", 10 * MINUTE, value="security")
    assert after == []  # nothing else rests on the team
    saved = record.snapshot()
    assert saved["values"]["team"] == "security"
    assert saved["settlements"] == {"team": "AcceptOther"}
    assert saved["settled_at"] == 10 * MINUTE
    assert saved["arrival"] == ["component", "team"]

    again = gil.OpenRecord.reopen(SCHEMA, saved)
    assert again.snapshot() == saved
    # The saved record reads back as a settled record, too.
    assert len(gil.records([saved])) == 1


def test_an_external_judgement_comes_back_in_the_answer() -> None:
    decider = gil.Decider(SCHEMA)  # nothing settled: no memory has evidence
    record = gil.OpenRecord(SCHEMA, "t1", MINUTE)
    (team,) = record.observe(decider, "summary", "printer jams")
    assert team["needs_external"] == [["summary", "printer jams"]]
    offered = record.offer_external(
        decider, "team", [{"value": "facilities", "probability": 0.9, "trusted": True}]
    )
    assert offered["candidates"][0]["value"] == "facilities"
    assert offered["source"] == "Model"
    assert offered["answered"]


def test_a_misplaced_record_is_refused_and_the_decider_keeps_working() -> None:
    decider = gil.Decider(SCHEMA, settled())
    misplaced = gil.records(
        [{"id": "bad", "settled_at": 9 * MINUTE, "sets": {"team": ["a", "b"]}}]
    )
    with pytest.raises(ValueError, match="record 'bad': 'team' takes one value"):
        decider.put(SCHEMA, misplaced)
    (team,) = gil.OpenRecord(SCHEMA, "t9", 10 * MINUTE).observe(
        decider, "component", "vpn"
    )
    assert team["candidates"][0]["value"] == "network"


def test_a_call_the_core_refuses_is_a_value_error() -> None:
    decider = gil.Decider(SCHEMA)
    record = gil.OpenRecord(SCHEMA, "t1", MINUTE)
    with pytest.raises(ValueError, match="observed; observe it instead"):
        record.settle(decider, "component", "Enter", MINUTE, value="vpn")
    with pytest.raises(ValueError, match="needs a value"):
        record.settle(decider, "team", "Accept", MINUTE)
    with pytest.raises(ValueError, match="probability"):
        record.settle(decider, "team", "Check", MINUTE, value="network")
    with pytest.raises(ValueError, match="unknown settlement kind"):
        record.settle(decider, "team", "Guess", MINUTE, value="network")
    with pytest.raises(ValueError, match="an id"):
        gil.OpenRecord(SCHEMA, " ", MINUTE)
    record.settle(decider, "team", "Reject", MINUTE)
    with pytest.raises(ValueError, match="not open"):
        record.answer_partial(decider, "team")


def test_a_tuning_captures_applies_and_goes_stale() -> None:
    tuning = gil.capture_tuning(SCHEMA, settled=100, target_precision=0.8)
    (team,) = tuning["attributes"]
    assert (team["attribute"], team["key_threshold"]) == ("team", 0.1)

    thresholds, _ = gil.select_layers(
        SCHEMA, "team", settled(), minimum_answered=1, decisions=False
    )
    promised = gil.record_promise(tuning, "team", thresholds)
    chosen = thresholds["key"]["chosen"]
    assert promised["attributes"][0]["key_promise"] == (
        None if chosen is None else chosen["promise"]
    )
    assert team["key_promise"] is None  # the tuning given is left as it was
    with pytest.raises(ValueError, match="no attribute 'lead'"):
        gil.record_promise(tuning, "lead", thresholds)

    bare = gil.Schema.from_dict(
        {
            "name": "ticket",
            "attributes": [
                {"name": "component", "role": "observed"},
                {"name": "summary", "role": "observed"},
                {"name": "team", "role": "decided"},
            ],
        }
    )
    applied = gil.apply_tuning(tuning, bare)
    assert (
        gil.capture_tuning(applied, 100, 0.8)["attributes"][0]["key_threshold"] == 0.1
    )

    assert gil.tuning_stale(tuning, SCHEMA, 105, 0.8) is None
    assert gil.tuning_stale(tuning, SCHEMA, 110, 0.8) == {
        "settled": {"chosen": 100, "now": 110}
    }
    other = gil.Schema.from_dict(
        {"name": "ticket", "attributes": [{"name": "team", "role": "decided"}]}
    )
    assert gil.tuning_stale(tuning, other, 100, 0.8) == "schema"

    # What it was asked with: each setting on its own, and the kinds and batches as sets.
    for changed in (
        {"target_precision": 0.85},
        {"minimum_answered": 20},
        {"counting": ["Accept"]},
        {"uncounted_batches": ["bulk"]},
        {"rule": "pooled"},
    ):
        asked = {"target_precision": 0.8, **changed}
        assert gil.tuning_stale(tuning, SCHEMA, 100, **asked) == "choice", changed
    both = gil.capture_tuning(
        SCHEMA, 100, 0.8, counting=["Correct", "Accept"], uncounted_batches=["b", "a"]
    )
    assert (
        gil.tuning_stale(
            both,
            SCHEMA,
            100,
            0.8,
            counting=["Accept", "Correct", "Accept"],
            uncounted_batches=["a", "b", "a"],
        )
        is None
    )
    assert gil.tuning_stale({**tuning, "choice": 0}, SCHEMA, 100, 0.8) == "choice"
    with pytest.raises(ValueError, match="target_precision must be in"):
        gil.tuning_stale(tuning, SCHEMA, 100, 1.5)
    with pytest.raises(ValueError, match="minimum_answered must be at least 1"):
        gil.capture_tuning(SCHEMA, 100, 0.8, minimum_answered=0)

    # A tuning carried from elsewhere: another version of the package or any count of records here is no reason; the score
    # scale and the settings it rests on are.
    assert tuning["scale"] >= 1
    assert gil.tuning_stale_carried(tuning, SCHEMA) is None
    assert gil.tuning_stale_carried({**tuning, "version": "0.0.1"}, SCHEMA) is None
    assert gil.tuning_stale_carried({**tuning, "scale": 0}, SCHEMA) == {
        "scale": {"chosen": 0, "now": tuning["scale"]}
    }
    assert gil.tuning_stale_carried(tuning, other) == "schema"
    assert gil.tuning_stale_carried({**tuning, "choice": 0}, SCHEMA) is None


def test_the_fingerprints_of_a_tuning_are_text_a_double_reading_json_cannot_round() -> None:
    tuning = gil.capture_tuning(SCHEMA, 100, 0.8)
    for key in ("schema", "choice"):
        assert isinstance(tuning[key], str)
        assert len(tuning[key]) == 16
        int(tuning[key], 16)

    # A reader that holds JSON numbers as doubles (a JavaScript `JSON.parse`) rounds an integer above 2^53.
    def as_doubles(text: str) -> dict[str, object]:
        return json.loads(text, parse_int=lambda digits: int(float(digits)))  # type: ignore[no-any-return]

    through = as_doubles(json.dumps(tuning))
    assert through == tuning
    assert gil.tuning_stale_carried(through, SCHEMA) is None  # type: ignore[arg-type]
    assert gil.tuning_stale(through, SCHEMA, 100, 0.8) is None  # type: ignore[arg-type]

    # A tuning an earlier version wrote, with the fingerprints as numbers, still reads — and is what a double rounds.
    numbers = {**tuning, "schema": int(tuning["schema"], 16), "choice": int(tuning["choice"], 16)}
    assert gil.tuning_stale_carried(numbers, SCHEMA) is None
    assert gil.tuning_stale(numbers, SCHEMA, 100, 0.8) is None
    assert gil.tuning_stale_carried(as_doubles(json.dumps(numbers)), SCHEMA) == "schema"  # type: ignore[arg-type]

    for bad in ("", "xyz", "+1", "0x10", "10000000000000000", -1, 1.5, True):
        with pytest.raises(ValueError, match="does not read"):
            gil.tuning_stale_carried({**tuning, "schema": bad}, SCHEMA)


def _replay(threshold: float | None, floor: float | None = None) -> gil.ThresholdReplay:
    chosen: gil.ThresholdChoice | None = None
    if threshold is not None:
        chosen = {
            "threshold": threshold,
            "precision": 0.9,
            "answer_rate": 0.5,
            "answered": 20,
            "lookups": 40,
            "answered_weight": 20.0,
            "effective_answered": 20.0,
            "similarity_floor": floor,
            "promise": 0.85,
            "promise_answered": 20.0,
        }
    return {
        "chosen": chosen,
        "most_precise": None,
        "lookups": 40,
        "candidates": 30,
        "keys": None,
    }


def test_a_choice_goes_on_the_schema_and_an_answer_reads_its_promise() -> None:
    layers: gil.LayerThresholds = {"key": _replay(1.5), "memory": _replay(0.6, 0.3)}
    tuned = SCHEMA.with_layers("team", layers)
    (team,) = gil.capture_tuning(tuned, 100, 0.8)["attributes"]
    assert (team["key_threshold"], team["memory_threshold"], team["memory_floor"]) == (
        1.5,
        0.6,
        0.3,
    )
    unset = tuned.with_layers("team", {"key": _replay(None), "memory": _replay(None)})
    (team,) = gil.capture_tuning(unset, 100, 0.8)["attributes"]
    assert (team["key_threshold"], team["memory_threshold"], team["memory_floor"]) == (
        None,
        None,
        None,
    )
    with pytest.raises(ValueError, match="not decided"):
        SCHEMA.with_layers("summary", layers)
    with pytest.raises(ValueError, match="no coarse level"):
        SCHEMA.with_coarse("team", layers)

    promised = gil.record_promise(gil.capture_tuning(tuned, 100, 0.8), "team", layers)
    assert gil.promise_of(promised, "team", "KeyMemory") == 0.85
    assert gil.promise_of(promised, "team", "SimilarRecord") == 0.85
    assert gil.promise_of(promised, "team", "None") is None
    assert gil.promise_of(promised, "team", "Model") is None
    assert gil.promise_of(promised, "lead", "KeyMemory") is None


def test_a_replay_or_a_decider_kept_on_one_thread_gives_the_same() -> None:
    records = settled()
    assert gil.select_layers(
        SCHEMA, "team", records, minimum_answered=1, threads=1
    ) == gil.select_layers(SCHEMA, "team", records, minimum_answered=1)
    values = {"component": "vpn", "summary": "drop again"}
    assert gil.Decider(SCHEMA, records, threads=1).answer(
        SCHEMA, "t9", "team", values
    ) == gil.Decider(SCHEMA, records).answer(SCHEMA, "t9", "team", values)
    with pytest.raises(ValueError, match="threads must be at least 1"):
        gil.Decider(SCHEMA, records, threads=0)
    with pytest.raises(ValueError, match="threads must be at least 1"):
        gil.select_coarse(SCHEMA, "team", records, threads=0)


def test_usage_counts_each_settlement_by_its_meaning() -> None:
    kept = {"sources": {"team": "KeyMemory"}, "promises": {"team": 0.9}}
    counts = gil.usage(
        SCHEMA,
        gil.records(
            [
                {"id": "u1", "settled_at": 1, "values": {"team": "network"},
                 "settlements": {"team": "Accept"}, "suggested": {"team": "network"}, **kept},
                {"id": "u2", "settled_at": 2, "values": {"team": "security"},
                 "settlements": {"team": "Correct"}, "suggested": {"team": "network"}, **kept},
                {"id": "u3", "settled_at": 3, "values": {"team": "facilities"},
                 "settlements": {"team": "CorrectOther"}, "suggested": {"team": "it"}},
                # turned down: the answer in view, nothing settled
                {"id": "u4", "settled_at": 4, "values": {}, "suggested": {"team": "network"}, **kept},
                # turned down and kept as such: the settlement a Reject
                {"id": "u5", "settled_at": 5, "values": {}, "settlements": {"team": "Reject"},
                 "suggested": {"team": "network"}, **kept},
            ]
        )
    )
    team = counts["team"]
    assert (
        team["decisions"],
        team["answered"],
        team["accepted"],
        team["corrected"],
        team["rejected"],
    ) == (5, 4, 1, 1, 2)
    assert team["corrected_other"] == 1
    assert team["right_weight"] / team["judged_weight"] == 0.5
    assert team["promise_sum"] / team["promised"] == pytest.approx(0.9)


def test_usage_tells_first_checks_from_audits_and_counts_promise_display() -> None:
    kept = {"sources": {"team": "KeyMemory"}, "promises": {"team": 0.9}, "suggested": {"team": "network"}}
    counts = gil.usage(
        SCHEMA,
        gil.records(
            [
                # first settled hidden, right; audited later by another settler
                {"id": "h1", "settled_at": 1, "values": {"team": "network"}, "settlements": {"team": "Check"},
                 "probabilities": {"team": 0.1}, **kept},
                {"id": "h1", "settled_at": 9, "values": {"team": "network"}, "settlements": {"team": "Check"},
                 "probabilities": {"team": 0.05}},
                {"id": "s1", "settled_at": 2, "values": {"team": "network"}, "settlements": {"team": "Accept"},
                 "promise_shown": {"team": {"shown": True, "probability": 0.5}}, **kept},
                {"id": "s2", "settled_at": 3, "values": {"team": "security"}, "settlements": {"team": "Correct"},
                 "promise_shown": {"team": {"shown": False, "probability": 0.5}}, **kept},
            ]
        )
    )
    team = counts["team"]
    assert (team["first_checks"], team["first_checks_right"], team["audits"]) == (1, 1, 1)
    assert team["first_checks_without_answer"] == 0
    assert team["promise_display"] == [
        {"probability": 0.5, "shown_accepted": 1, "shown_corrected": 0, "hidden_accepted": 0, "hidden_corrected": 1}
    ]


def test_usage_counts_a_first_check_that_kept_the_answer_without_its_layer_as_answered() -> None:
    counts = gil.usage(
        SCHEMA,
        gil.records(
            [
                {"id": "k1", "settled_at": 1, "values": {"team": "network"}, "settlements": {"team": "Check"},
                 "probabilities": {"team": 0.1}, "suggested": {"team": "network"}},
                {"id": "k2", "settled_at": 2, "values": {"team": "network"}, "settlements": {"team": "Check"},
                 "probabilities": {"team": 0.1}},
            ]
        )
    )
    team = counts["team"]
    assert (team["decisions"], team["answered"]) == (2, 1)
    assert (team["first_checks"], team["first_checks_right"], team["first_checks_without_answer"]) == (1, 1, 1)


def test_a_picked_decision_is_learned_and_counted_apart() -> None:
    decider = gil.Decider(SCHEMA, settled())
    record = gil.OpenRecord(SCHEMA, "t8", 8 * MINUTE)
    (team,) = record.observe(decider, "component", "vpn")
    record.settle(decider, "team", "Picked", 8 * MINUTE, value="facilities", shown=team)
    saved = record.snapshot()
    assert saved["settlements"] == {"team": "Picked"}
    counts = gil.usage(SCHEMA, gil.records([saved]))["team"]
    assert (counts["decisions"], counts["answered"]) == (1, 0)
    assert (counts["picked"], counts["picked_judged"], counts["picked_right"]) == (1, 1, 0)
    assert counts["judged_weight"] == 0


def test_a_reopened_record_keeps_what_was_in_view_for_usage() -> None:
    decider = gil.Decider(SCHEMA, settled())
    record = gil.OpenRecord(SCHEMA, "t9", 9 * MINUTE)
    (team,) = record.observe(decider, "component", "vpn")
    value = team["candidates"][0]["value"]
    record.settle(decider, "team", "Accept", 9 * MINUTE, value=value, shown=team, promise=0.9)
    saved = record.snapshot()
    assert (saved["suggested"], saved["sources"], saved["promises"]) == (
        {"team": value},
        {"team": team["source"]},
        {"team": 0.9},
    )
    again = gil.OpenRecord.reopen(SCHEMA, saved).snapshot()
    assert (again["suggested"], again["sources"]) == (saved["suggested"], saved["sources"])
    assert gil.usage(SCHEMA, gil.records([again]))["team"]["accepted"] == 1

    record.settle(decider, "team", "CorrectOther", 10 * MINUTE, value="it", suggested="facilities")
    other = record.snapshot()
    assert other["suggested"] == {"team": "facilities"} and "sources" not in other
    with pytest.raises(ValueError, match="promise in view"):
        record.settle(decider, "team", "Accept", 11 * MINUTE, value=value, shown=team, promise=1.5)


def test_a_promise_carried_from_another_store_is_kept_apart_and_counted_apart() -> None:
    decider = gil.Decider(SCHEMA, settled())
    record = gil.OpenRecord(SCHEMA, "t9", 9 * MINUTE)
    (team,) = record.observe(decider, "component", "vpn")
    value = team["candidates"][0]["value"]
    record.settle(decider, "team", "Accept", 9 * MINUTE, value=value, shown=team, promise=0.8, promise_carried=True)
    saved = record.snapshot()
    assert saved["promises_carried"] == ["team"]
    assert gil.OpenRecord.reopen(SCHEMA, saved).snapshot()["promises_carried"] == ["team"]
    counts = gil.usage(SCHEMA, gil.records([saved]))["team"]
    assert (counts["promised"], counts["carried_promised"], counts["carried_judged_weight"]) == (1, 1, 1.0)

    # Settled again without the mark, the earlier one is gone; the mark needs a promise.
    record.settle(decider, "team", "Accept", 10 * MINUTE, value=value, shown=team, promise=0.8)
    assert "promises_carried" not in record.snapshot()
    with pytest.raises(ValueError, match="carried promise is a promise"):
        record.settle(decider, "team", "Accept", 11 * MINUTE, value=value, shown=team, promise_carried=True)


def test_an_answer_with_no_candidate_has_no_source() -> None:
    decider = gil.Decider(SCHEMA)
    record = gil.OpenRecord(SCHEMA, "t9", 9 * MINUTE)
    (team,) = record.observe(decider, "component", "vpn")
    assert team["candidates"] == [] and not team["answered"]
    assert team["source"] is None
    assert gil.promise_of({"attributes": []}, "team", team["source"]) is None


def test_a_blank_value_offered_by_a_judge_outside_gil_is_refused() -> None:
    schema = gil.Schema.from_dict(
        {
            "name": "ticket",
            "attributes": [
                {"name": "summary", "role": "observed"},
                {"name": "note", "role": "decided"},
            ],
        }
    )
    decider = gil.Decider(schema)
    record = gil.OpenRecord(schema, "t1", MINUTE)
    ok = record.offer_external(decider, "note", [{"value": "high", "probability": 0.9, "trusted": True}])
    assert ok["answered"] and ok["source"] == "Model"
    with pytest.raises(ValueError, match="offered a blank value for 'note'"):
        record.offer_external(decider, "note", [{"value": "", "probability": 0.9, "trusted": True}])


def test_answers_and_counts_carry_exactly_the_typed_keys() -> None:
    decider = gil.Decider(SCHEMA, settled())
    record = gil.OpenRecord(SCHEMA, "t9", 9 * MINUTE)
    (team,) = record.observe(decider, "component", "vpn")
    assert set(team) == set(gil.Answer.__annotations__)
    assert set(team["candidates"][0]) == set(gil.Candidate.__annotations__)
    counts = gil.usage(SCHEMA, gil.records([record.snapshot() | {"suggested": {"team": "x"}, "sources": {"team": "KeyMemory"}}]))
    assert set(counts["team"]) == set(gil.AttributeUsage.__annotations__)


def test_a_check_of_a_class_is_right_when_the_value_settled_is_of_the_class() -> None:
    held = gil.records(
        [
            {"id": "k1", "settled_at": 1, "values": {"code": "8471"}, "settlements": {"code": "Check"},
             "probabilities": {"code": 0.1}, "suggested": {"code": "84"}},
        ]
    )
    for coarse, right in [({"coarse": {"prefix": 2}}, 1), ({}, 0)]:
        schema = gil.Schema.from_dict({"name": "item", "attributes": [{"name": "code", "role": "decided", **coarse}]})
        assert gil.usage(schema, held)["code"]["first_checks_right"] == right


def test_an_attribute_whose_own_settlements_went_makes_the_tuning_stale() -> None:
    """The records as many, one attribute's values handed over as filled: nothing of it is counted any more."""

    def settled(kind: str) -> gil.Records:
        return gil.records(
            [
                {
                    "id": f"t{i}",
                    "settled_at": i,
                    "values": {"summary": "vpn drops", "team": "network"},
                    "settlements": {"team": kind},
                }
                for i in range(30)
            ]
        )

    counting = ["Enter", "Check"]
    before = gil.count_settled(SCHEMA, settled("Enter"), counting)
    assert before["records"] == 30 and before["attributes"]["team"] == 30
    after = gil.count_settled(SCHEMA, settled("Fill"), counting)
    assert after["records"] == 30 and after["attributes"]["team"] == 0
    tuning = gil.capture_tuning(SCHEMA, before, 0.8, counting=counting)
    assert gil.tuning_stale(tuning, SCHEMA, before, 0.8, counting=counting) is None
    assert gil.tuning_stale(tuning, SCHEMA, after, 0.8, counting=counting) == {
        "attribute_settled": {"attribute": "team", "chosen": 30, "now": 0}
    }
    # A number of records alone judges no attribute.
    assert gil.tuning_stale(tuning, SCHEMA, 30, 0.8, counting=counting) is None
    # Nor does a tuning that knew none: its JSON has no count to read.
    unknown = gil.capture_tuning(SCHEMA, 30, 0.8, counting=counting)
    assert all("settled" not in a for a in unknown["attributes"])
    assert gil.tuning_stale(unknown, SCHEMA, after, 0.8, counting=counting) is None
    # The batches left out are in neither count.
    batch = [{"id": "b", "settled_at": 99, "values": {"team": "network"}, "batch": "bulk"}]
    left_out = gil.count_settled(SCHEMA, gil.records(batch), uncounted_batches=["bulk"])
    assert left_out["records"] == 0 and left_out["attributes"]["team"] == 0
