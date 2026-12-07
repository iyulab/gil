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
