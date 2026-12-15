"""A judge outside Gil where a value to catch holds a record back (experimental)."""

import pytest

import gil

SCHEMA = gil.Schema.from_dict(
    {
        "name": "log",
        "attributes": [
            {"name": "template", "role": "observed"},
            {"name": "level", "role": "decided", "must_catch": ["high"], "ask_when_caught": True},
        ],
    }
)


def line(i: int, template: str, level: str, shown: str | None = None) -> dict:
    record = {"id": f"r{i:04}", "settled_at": i, "values": {"template": template, "level": level}}
    if shown is not None:
        record |= {
            "settlements": {"level": "Correct"},
            "suggested": {"level": shown},
            "sources": {"level": "Model"},
            "scores": {"level": 0.7},
        }
    return record


def test_a_trusted_judgement_answers_a_held_record() -> None:
    rows = [line(i, "mixed", "low") for i in range(299)] + [line(299, "mixed", "high")]
    decider = gil.Decider(SCHEMA, gil.records(rows))
    record = gil.OpenRecord(SCHEMA, "new", 1_000)
    (held,) = record.observe(decider, "template", "mixed")
    assert held["caught"] and not held["answered"]
    assert held["needs_external"] == [["template", "mixed"]]
    judged = record.offer_external(
        decider, "level", [{"value": "low", "probability": 0.99, "trusted": True}]
    )
    assert judged["answered"] and judged["source"] == "Model"


def test_the_held_decisions_read_from_records_and_choose_a_threshold() -> None:
    rows = [line(0, "mixed", "high", "low")]  # nothing held the first back
    for i in range(1, 1_001):
        level = "high" if i % 10 == 0 else "low"
        rows.append(line(i, "mixed", level, level))
    held = gil.held_decisions(SCHEMA, "level", gil.records(rows))
    assert len(held) == 1_000
    assert set(held[0]) == set(gil.JudgedDecision.__annotations__)

    found = gil.select_held_threshold(["high"], held, 0.9, 30, miss_ceiling=0.05)
    assert set(found) == set(gil.HeldReplay.__annotations__)
    assert found["chosen"] is not None and found["missed"] == 0.0
    assert found["effective_to_catch"] == 100.0
    # A tenth of the values to catch let through: precise enough, and over the ceiling.
    for decision in held[:200]:
        decision["value"] = "low"
    found = gil.select_held_threshold(["high"], held, 0.9, 30, miss_ceiling=0.05)
    assert found["precision"]["chosen"] is not None
    assert found["chosen"] is None and found["miss_threshold"] is None


def test_what_the_core_refuses_is_a_value_error() -> None:
    case = {"id": "a", "settled_at": 1, "score": 0.5, "value": "low", "settled": "low"}
    for catch, decision, ceiling in [
        ([], case, 0.05),
        (["high"], case, 1.0),
        (["high"], {k: v for k, v in case.items() if k != "value"}, 0.05),
        (["high"], case | {"score": float("nan")}, 0.05),
    ]:
        with pytest.raises(ValueError):
            gil.select_held_threshold(catch, [decision], 0.9, 30, miss_ceiling=ceiling)
    with pytest.raises(TypeError):
        gil.select_held_threshold("high", [case], miss_ceiling=0.05)
