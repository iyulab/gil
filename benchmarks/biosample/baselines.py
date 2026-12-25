"""Stronger baselines on the stream of ``compare.py``, and how much of a result comes from picking the threshold.

    OMP_NUM_THREADS=1 uv run --with numpy --with scipy --with scikit-learn --with iyulab-gil==0.18.0 \\
        python benchmarks/biosample/baselines.py human.jsonl.gz --out baselines.json

Records, fields, split and test lookups are those of ``compare.py``: each lookup asks for one of six fields, given the
others. Every arm is a proposer and a way of picking its threshold.

Proposers — each is asked about a record before it learns from it, during the training records and the test records:
  recommender     The association-rule recommender of ``compare.py``, its rules mined again every 100 records.
  key-mode        For every filled field and every pair of them, the value most often settled with it (at least 5
                  records); the answer whose share has the highest lower bound (Wilson, z 1.645).
  random-forest   scikit-learn's, 200 trees on one-hot fields, fitted again every 1,500 records.
  boosting        scikit-learn's histogram gradient boosting, the 254 commonest values of each field, likewise. Its
                  settings had the lowest log loss of six on the last sixth of the training records
                  (``sex`` and ``cell_type``).
  gil             Gil's two layers over the other five fields; ``gil-key-fields`` narrows the fields that key an answer.
The two classifiers can answer a value once it has settled five times.

LAFF is not among them. It suggests through Bayesian networks whose edges its replication package finds by hill climbing on
the BIC, from no edges, one at a time; ``laff_edges`` computes that first step, and where no pair of fields gains, the
networks are empty and suggest nothing from the other fields.

Thresholds — picked from the training records alone:
  split           The lowest whose answers hold the target on the last 15% of the training records (at least 10 answers).
  ltt             Learn then Test on the same 15%: the lowest of 20 score quantiles that an exact binomial test passes, with
                  an error of 0.05 over all of them (Bonferroni). Free of distributional assumptions.
  replay          Gil's: the whole of the training records replayed (``select_score_threshold``, ``select_layers``).
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from itertools import combinations

import gil
import numpy as np
from compare import (
    EPOCH_2000,
    FIELDS,
    KEY_FIELDS_MINIMUM,
    MIN_ANSWERED,
    MIN_FILLED,
    SEED,
    TRAIN,
    Recommender,
    answer,
    choose_tau,
    gil_records,
    promise,
    read,
    wilson,
)
from scipy.stats import binom
from sklearn.ensemble import HistGradientBoostingClassifier, RandomForestClassifier
from sklearn.preprocessing import OneHotEncoder, OrdinalEncoder

TARGETS = (0.8, 0.9, 0.95)
REMINE_EVERY = 100
REFIT_EVERY = 1500
MIN_SUPPORT = 5
LTT_ERROR = 0.05
LTT_CANDIDATES = 20

# (record index, score, right); a lookup the proposer has no answer for is left out
Scored = list[tuple[int, float, bool]]


def lookups_of(docs: list[dict[str, str]], field: str):
    for i, d in enumerate(docs):
        if field in d:
            yield i, d[field], {g: w for g, w in d.items() if g != field}


# ---------------------------------------------------------------- proposers


def recommender(docs: list[dict[str, str]], _: str) -> dict[str, Scored]:
    """All fields at once: the rules are mined for the six together."""
    out: dict[str, Scored] = {f: [] for f in FIELDS}
    for start in range(REMINE_EVERY, len(docs), REMINE_EVERY):
        model = Recommender(docs[:start], FIELDS)
        for i in range(start, min(start + REMINE_EVERY, len(docs))):
            for f, v in docs[i].items():
                r = model.rank(f, {g: w for g, w in docs[i].items() if g != f})
                if r:
                    out[f].append((i, r[0][1], r[0][0] == v))
    return out


def key_mode(docs: list[dict[str, str]], field: str) -> dict[str, Scored]:
    counts: dict[tuple, Counter[str]] = defaultdict(Counter)
    out: Scored = []
    for i, truth, ctx in lookups_of(docs, field):
        items = sorted(ctx.items())
        keys = [(x,) for x in items] + list(combinations(items, 2))
        best: tuple[float, int, str] | None = None
        for key in keys:
            seen = counts.get(key)
            if not seen:
                continue
            n = sum(seen.values())
            if n < MIN_SUPPORT:
                continue
            value, k = min(seen.items(), key=lambda x: (-x[1], x[0]))
            low, _ = wilson(k, n, 1.645)
            assert low is not None
            if best is None or (low, n) > best[:2]:
                best = (low, n, value)
        if best is not None:
            out.append((i, best[0], best[2] == truth))
        for key in keys:
            counts[key][truth] += 1
    return {field: out}


def classifier(docs: list[dict[str, str]], field: str, kind: str) -> dict[str, Scored]:
    others = [f for f in FIELDS if f != field]
    rows = list(lookups_of(docs, field))
    x = np.array([[ctx.get(f, "") for f in others] for _, _, ctx in rows], dtype=object)
    y = np.array([v for _, v, _ in rows], dtype=object)
    at = np.array([i for i, _, _ in rows])
    out: Scored = []
    for start in range(REFIT_EVERY, len(docs), REFIT_EVERY):
        train, test = at < start, (at >= start) & (at < start + REFIT_EVERY)
        if not test.any():
            continue
        seen = Counter(y[train])
        common = {v for v, n in seen.items() if n >= MIN_SUPPORT}
        labels = np.array([v if v in common else "\0other" for v in y[train]])
        if len(set(labels)) < 2:
            continue
        if kind == "random-forest":
            encoder = OneHotEncoder(handle_unknown="ignore", min_frequency=2)
            model = RandomForestClassifier(200, random_state=SEED, n_jobs=1)
        else:
            encoder = OrdinalEncoder(
                handle_unknown="use_encoded_value",
                unknown_value=np.nan,
                max_categories=254,
            )
            model = HistGradientBoostingClassifier(
                categorical_features=list(range(len(others))),
                max_iter=30,
                learning_rate=0.2,
                max_leaf_nodes=8,
                l2_regularization=10,
                early_stopping=False,
                random_state=SEED,
            )
        model.fit(encoder.fit_transform(x[train]), labels)
        p = model.predict_proba(encoder.transform(x[test]))
        for i, truth, row in zip(at[test], y[test], p, strict=True):
            best = int(np.argmax(row))
            value = model.classes_[best]
            if value != "\0other":
                out.append((int(i), float(row[best]), bool(value == truth)))
    return {field: out}


def propose(
    job: tuple[str, str, list[dict[str, str]]],
) -> tuple[str, dict[str, Scored]]:
    name, field, docs = job
    if name == "recommender":
        return name, recommender(docs, field)
    if name == "key-mode":
        return name, key_mode(docs, field)
    return name, classifier(docs, field, name)


def laff_edges(docs: list[dict[str, str]], common: int | None = None) -> dict:
    """What the first edge between each pair of fields gains in BIC, as LAFF's structure search counts it — an empty field
    a value of its own, every value of the parent a column — over all values, or the ``common`` commonest of each field."""
    columns = {f: [d.get(f, "unknown") for d in docs] for f in FIELDS}
    if common is not None:
        for f, column in columns.items():
            top = {v for v, _ in Counter(column).most_common(common)}
            columns[f] = [v if v in top else "\0other" for v in column]
    n = len(docs)
    gains = {}
    for a, b in combinations(FIELDS, 2):  # the gain is the same either way round
        one, two = Counter(columns[a]), Counter(columns[b])
        both = Counter(zip(columns[a], columns[b], strict=True))
        likelihood = sum(
            k * math.log(k * n / (one[x] * two[y])) for (x, y), k in both.items()
        )
        gains[f"{a} - {b}"] = likelihood - math.log(n) / 2 * (len(one) - 1) * (
            len(two) - 1
        )
    best = max(gains, key=lambda e: gains[e])
    return {
        "values": common,
        "gaining": sum(g > 0 for g in gains.values()),
        "best": best,
        "gain": gains[best],
    }


# ---------------------------------------------------------------- thresholds


def ltt(scored: list[tuple[float, bool]], target: float) -> float | None:
    """The lowest of ``LTT_CANDIDATES`` score quantiles whose answers pass the test that their precision is below target."""
    if not scored:
        return None
    s = np.array([x for x, _ in scored])
    ok = np.array([y for _, y in scored])
    candidates = np.unique(np.quantile(s, np.arange(LTT_CANDIDATES) / LTT_CANDIDATES))
    passed = [
        t
        for t in candidates
        if binom.sf(ok[s >= t].sum() - 1, (s >= t).sum(), target)
        <= LTT_ERROR / LTT_CANDIDATES
    ]
    return float(min(passed)) if passed else None


def replayed(scored: Scored, target: float) -> float | None:
    chosen = gil.select_score_threshold(
        [
            {
                "id": str(i),
                "settled_at": (EPOCH_2000 + i) * 10_000_000,
                "score": s,
                "right": ok,
            }
            for i, s, ok in scored
        ],
        target,
        MIN_ANSWERED,
    )["chosen"]
    return chosen["threshold"] if chosen else None


def judged(scored: Scored, cut: int, target: float, way: str) -> tuple[int, int]:
    """Test answers and how many were right."""
    calibration = [(s, ok) for i, s, ok in scored if int(TRAIN * cut) <= i < cut]
    if way == "split":
        tau = choose_tau(calibration, target)
    elif way == "ltt":
        tau = ltt(calibration, target)
    else:
        tau = replayed([x for x in scored if x[0] < cut], target)
    if tau is None:
        return 0, 0
    kept = [ok for i, s, ok in scored if i >= cut and s >= tau]
    return len(kept), sum(kept)


# ---------------------------------------------------------------- Gil's layers


def gil_field(
    job: tuple[str, list[dict], int, bool],
) -> dict[tuple[float, str], tuple[int, int]]:
    """Answers and right answers of Gil's layers on the test lookups of one field, by target and way."""
    field, rows, cut, narrow = job
    records = gil_records(rows, [])
    out: dict[tuple[float, str], tuple[int, int]] = {}
    for target in TARGETS:
        decided = {"name": field, "role": "decided"}
        definition = {
            "name": "biosample",
            "attributes": [
                {"name": f, "role": "observed"} for f in FIELDS if f != field
            ]
            + [decided],
        }
        if narrow:
            keys = gil.select_key_fields(
                gil.Schema.from_dict(definition),
                field,
                gil.records(records[:cut]),
                target,
                KEY_FIELDS_MINIMUM,
            )["key_fields"]
            if keys is not None:
                decided["key_fields"] = keys
        schema = gil.Schema.from_dict(definition)
        _, decisions = gil.select_layers(
            schema, field, gil.records(records), target, MIN_ANSWERED
        )
        decisions = [d for d in decisions or [] if d["settled"] is not None]
        chosen, _ = gil.select_layers(
            schema,
            field,
            gil.records(records[:cut]),
            target,
            MIN_ANSWERED,
            decisions=False,
        )
        kc, mc = chosen["key"]["chosen"], chosen["memory"]["chosen"]
        thresholds = {
            "replay": (
                kc["threshold"] if kc else None,
                mc["threshold"] if mc else None,
                mc["similarity_floor"] if mc else None,
            )
        }
        calibration = [
            d for d in decisions if int(TRAIN * cut) < int(d["record"]) <= cut
        ]
        for way, pick in (("split", choose_tau), ("ltt", ltt)):
            keyed = [
                (d["key"]["strength"], d["key"]["value"] == d["settled"])
                for d in calibration
                if d.get("key") is not None
            ]
            key_t = pick(keyed, target)
            rest = [
                (d["similar"]["score"], d["similar"]["value"] == d["settled"])
                for d in calibration
                if d.get("similar") is not None
                and answer(d, key_t, None, None)[0] is None
            ]
            thresholds[way] = (key_t, pick(rest, target), None)
        test = [d for d in decisions if int(d["record"]) > cut]
        for way, t in thresholds.items():
            answers = [(answer(d, *t)[0], d["settled"]) for d in test]
            out[target, way] = (
                sum(a is not None for a, _ in answers),
                sum(a is not None and a == s for a, s in answers),
            )
    return out


def main() -> int:
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument("stream", help="the stream prepare.py wrote")
    ap.add_argument("--out", required=True, help="results (JSON)")
    ap.add_argument("--jobs", type=int, default=6)
    args = ap.parse_args()

    rows = [
        r
        for r in read(args.stream)
        if sum(f in r["targets"] for f in FIELDS) >= MIN_FILLED
    ]
    docs = [{f: r["targets"][f] for f in FIELDS if f in r["targets"]} for r in rows]
    cut = int(TRAIN * len(docs))
    scored: dict[str, dict[str, Scored]] = defaultdict(dict)
    jobs = [("recommender", "", docs)] + [
        (name, f, docs)
        for name in ("key-mode", "random-forest", "boosting")
        for f in FIELDS
    ]
    results: dict[str, dict] = {}
    edges = [laff_edges(docs[:cut], common) for common in (None, 200, 100, 50, 20)]
    with ProcessPoolExecutor(args.jobs) as pool:
        layers = {
            name: list(pool.map(gil_field, [(f, rows, cut, narrow) for f in FIELDS]))
            for name, narrow in (("gil", False), ("gil-key-fields", True))
        }
        for name, part in pool.map(propose, jobs):
            print(name, *part, file=sys.stderr, flush=True)
            scored[name].update(part)
    for target in TARGETS:
        for name, by_field in scored.items():
            for way in ("split", "ltt", "replay"):
                per = {f: judged(s, cut, target, way) for f, s in by_field.items()}
                results[f"{name} {way} {target}"] = promise(
                    sum(a for a, _ in per.values()),
                    sum(c for _, c in per.values()),
                    target,
                ) | {"per_field": per}
        for name, fields in layers.items():
            for way in ("split", "ltt", "replay"):
                per = {f: r[target, way] for f, r in zip(FIELDS, fields, strict=True)}
                results[f"{name} {way} {target}"] = promise(
                    sum(a for a, _ in per.values()),
                    sum(c for _, c in per.values()),
                    target,
                ) | {"per_field": per}
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"laff_edges": edges, "answers": results}, f, indent=1)
    for e in edges:
        print("LAFF's first edge", e)
    for name, r in results.items():
        p = "-" if r["precision"] is None else f"{r['precision']:.3f}"
        print(
            f"{name:<34}{r['answered']:>7,}{p:>8}  held {r['held']!s:<6} kept {r['kept']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
