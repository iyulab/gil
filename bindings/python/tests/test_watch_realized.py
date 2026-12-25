"""A keeper that says when the answers stopped keeping the promise (experimental), through Python."""

from __future__ import annotations

import pytest

import gil

MINUTE = 60 * 10_000_000

SCHEMA = gil.Schema.from_dict(
    {
        "name": "ticket",
        "attributes": [
            {"name": "component", "role": "observed"},
            {"name": "team", "role": "decided"},
        ],
    }
)


def judged(start: int, stop: int) -> gil.Records:
    """Records whose team answer was accepted on the even ones and corrected on the odd."""
    return gil.records(
        {
            "id": f"t{i}",
            "settled_at": (i + 1) * MINUTE,
            "values": {"component": f"c{i % 7}", "team": "network"},
            "settlements": {"team": "Accept" if i % 2 == 0 else "Correct"},
        }
        for i in range(start, stop)
    )


def test_a_keeper_told_to_watch_names_the_attribute_whose_answers_fell_short() -> None:
    for watch, expected in [
        (True, {"realized": {"attribute": "team", "right": 50, "judged": 100}}),
        (False, None),
    ]:
        keeper = gil.Keeper(SCHEMA, target_precision=0.9, minimum_answered=5, watch_realized=watch)
        decider = gil.Decider(SCHEMA)
        keeper.settle(decider, judged(0, 100))
        keeper.rechoose()
        assert keeper.stale() == expected


def test_the_watch_without_a_keeper_says_what_a_keeper_says() -> None:
    expected = {"realized": {"attribute": "team", "right": 50, "judged": 100}}
    assert gil.stale_realized(SCHEMA, "team", judged(0, 100), 0.9) == expected
    assert gil.stale_realized(SCHEMA, "team", judged(0, 99), 0.9) is None
    assert gil.stale_realized(SCHEMA, "team", judged(0, 100), 0.65) is None
    with pytest.raises(ValueError, match="'component' is not a decided attribute"):
        gil.stale_realized(SCHEMA, "component", judged(0, 100), 0.9)
    with pytest.raises(ValueError, match="target_precision must be in"):
        gil.stale_realized(SCHEMA, "team", judged(0, 100), 1.5)


def answered(start: int, stop: int, value: str, given: str) -> list[dict]:
    """Records settled as `value` with the answer `given` in view."""
    return [
        {
            "id": f"t{i}",
            "settled_at": (i + 1) * MINUTE,
            "values": {"component": f"c{i % 7}", "team": value},
            "settlements": {"team": "Accept" if given == value else "Correct"},
            "suggested": {"team": given},
        }
        for i in range(start, stop)
    ]


def test_a_new_value_answered_with_an_old_one_shows_by_value_while_the_average_holds() -> None:
    records = gil.records(
        answered(0, 200, "network", "network")
        + answered(200, 220, "platform", "network")
        + answered(220, 400, "network", "network")
    )
    assert gil.stale_realized(SCHEMA, "team", records, 0.9) is None
    assert gil.realized_values(SCHEMA, "team", records) == [
        {"value": "network", "right": 30, "judged": 30, "unjudged": 0, "before": 0, "since": 400},
        {
            "value": "platform",
            "right": 0,
            "judged": 20,
            "unjudged": 0,
            "given_instead": "network",
            "before": 200,
            "since": 200,
        },
    ]
    untold = [{k: v for k, v in line.items() if k != "settlements"} for line in answered(0, 3, "platform", "network")]
    assert gil.realized_values(SCHEMA, "team", gil.records(untold)) == [
        {"value": "platform", "right": 0, "judged": 0, "unjudged": 3, "before": 0, "since": 3}
    ]
    with pytest.raises(ValueError, match="'component' is not a decided attribute"):
        gil.realized_values(SCHEMA, "component", records)
