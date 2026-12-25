# NCBI BioSample: an association-rule recommender and Gil

This benchmark compares Gil with the value recommender of the CEDAR metadata workbench — an association-rule
recommender — on the same public records and the same information. Both suggest the value of one field of a
BioSample record from the record's other fields. The comparison asks two things: how well the recommender ranks values
(mean reciprocal rank, MRR) under a random split and under a split in submission order, and how many values each can
answer while holding a target precision on records that come later.

## Summary

On NCBI BioSample human samples (the first record of each submission batch — one owner's records on one day; six
fields — tissue, sex, cell line, cell type and disease as in CEDAR's evaluation, age in place of ethnicity; the 21,142
records with at least three of them filled), we re-implemented the association-rule recommender from its published
source and compared it with Gil on the same information — the other five fields — training on the first 85% in
submission order and testing on the last 15%. A random 85/15 split did not overstate the recommender's MRR here (0.316
vs 0.309 in time order). The difference is in what each can promise: with a score threshold chosen on a random split
for 90% precision, the recommender answered 160 test lookups at 82.5%; Gil, choosing its thresholds by replaying the
records in the order they were settled and narrowing the fields that key each one, answered 1,065 at 95.6%. At 80% the
recommender kept its target (489 answers at 80.8%) and Gil answered 1,344 at 93.2%; at 95% the recommender found no
threshold that reached it. Mining the recommender's rules again as test records settle, as Gil keeps learning from
them, raised its answers at 80% only to 577 (from 489, at 78.9%), and no recommender arm kept a target by the lower
end of its interval — the end Gil states its own promise by.

Against [stronger baselines](#stronger-baselines-and-what-picking-the-threshold-does) the picture is mixed. Gradient
boosting and a most-frequent-value lookup, with thresholds picked on a plain split, answered more than Gil at 0.8, as many
at 0.9 and fewer at 0.95. But picking on a split missed the target in 7 of 18 arms, and Gil's replay in none, whichever
method proposed the values; with every threshold picked by the replay, Gil's layers answered about 1.5 times as many as
the best of the others.

## What is compared

**Data.** The NCBI BioSample full dump (`biosample_set.xml.gz` from <https://ftp.ncbi.nlm.nih.gov/biosample/>), as
downloaded on 2026-09-27: 59,703,237 records, 1,505,698 of them in the `Human.1.0` package. NCBI replaces the dump as
records arrive, so a later download gives a longer stream and different numbers; `ids.txt.gz` lists the 30,375 records of
the stream below, and `prepare.py --ids` takes them out of a later dump (SHA-256 of the unpacked list:
`923d5146b2caed4b585d063345107967c9999d7c395cf87a6f1095994e0f8018`). Records NCBI has edited since then will differ.

**Stream.** `prepare.py` keeps the first record — earliest `submission_date`, then lowest `id` — of each submission
batch, the records one owner submitted on one day: 30,375 records, in submission order. Records within a batch are
usually filled alike, so keeping all of them would let both methods answer a batch from its own earlier records. The
six fields are taken by their harmonized attribute names: `tissue`, `sex`, `age`, `cell_line`, `cell_type`,
`disease` — the harmonized attributes filled most often among those records, leaving out names, identifiers, providers,
sample types, dates, places and free text, and any field with more distinct values than half its filled records. A value is trimmed and lower
cased; values that mean "no value" (`not applicable`, `missing`, `unknown` …) are dropped, by the list the LAFF
replication package uses for the same BioSample package (Belgacem et al., *A Machine Learning Approach for Automated
Filling of Categorical Fields in Data Entry Forms*, ACM TOSEM 2022, [doi:10.1145/3533021](https://doi.org/10.1145/3533021)).
Every other non-empty attribute is kept as the record's context.

**Split.** `compare.py` keeps the 21,142 records with at least three of the six fields filled, as CEDAR's evaluation
does. The first 17,970 (85%) in submission order are for training and the last 3,172 for testing. A test lookup asks for
one filled field of a test record, given the record's other filled fields among the six: 11,347 lookups.

**The recommender.** CEDAR's value recommender (Martínez-Romero et al., *Using association rule mining and ontologies
to generate metadata recommendations from multiple biomedical databases*, Database 2019, baz059), re-implemented from
its published source (`metadatacenter/cedar-valuerecommender-server`): rules mined by Apriori with support of at least
5 records and confidence of at least 0.3, one item as consequent and at most four as antecedent. A value's score is,
over the rules for the field whose antecedent shares an item with the context, the best Jaccard similarity of
antecedent and context times the rule's confidence; values scoring zero are dropped. To answer at a target precision it
takes the lowest threshold on its top score at which at least 10 answers hold the target on a calibration split of the
training records — 85/15 at random (`recommender-tau-random`) or in submission order (`recommender-tau-time`) — and
answers a test lookup when its top score reaches that threshold. The `-online` arms keep those thresholds and mine
the rules again from every record settled so far each time 100 more test records have settled, so the recommender also
learns during the test records.

**Gil.** One schema per field, the field decided and the other five observed. `select_layers` chooses the key and
similar-record thresholds by replaying the training records in submission order; the test lookups are answered at those
thresholds from the decision records of a replay of all records, in which each record is asked about before it is
settled — so Gil keeps learning from settled test records, as it would in use, while the recommender stays as trained.
`gil-key-fields` first narrows the fields that key each decided field with `select_key_fields` on the training records
(at least 30 answers). `gil-context` also observes the owner and every other attribute named in at least 50 records;
`gil-context-key-fields` narrows those too.

A target is **held** unless the upper end of the answers' 95% Wilson interval falls below it, and **kept** when the
interval's lower end reaches it — the sense in which Gil states its own promise.

## Running it

Python 3.11 or later; `prepare.py` needs only the standard library, `compare.py` needs `numpy` and `iyulab-gil`.

```
curl -O https://ftp.ncbi.nlm.nih.gov/biosample/biosample_set.xml.gz
uv run python benchmarks/biosample/prepare.py biosample_set.xml.gz --out human.jsonl.gz
uv run --with numpy --with iyulab-gil==0.18.0 python benchmarks/biosample/compare.py human.jsonl.gz --out results-0.9.json
uv run --with numpy --with iyulab-gil==0.18.0 python benchmarks/biosample/compare.py human.jsonl.gz --target 0.8 --out results-0.8.json
uv run --with numpy --with iyulab-gil==0.18.0 python benchmarks/biosample/compare.py human.jsonl.gz --target 0.95 --out results-0.95.json
OMP_NUM_THREADS=1 uv run --with numpy --with scipy --with scikit-learn --with iyulab-gil==0.18.0 python benchmarks/biosample/baselines.py human.jsonl.gz --out baselines.json
```

`prepare.py` reads the 4.9 GB dump once (about 12 minutes on a recent laptop); `compare.py` takes a few minutes per target and `baselines.py`
about five in all. The results file holds every arm's answers by field and layer, the thresholds chosen and the fields chosen to key each
field.

## Results

Measured with `iyulab-gil` 0.18.0 on the 2026-09-27 dump; 0.7.0 and 0.8.0 gave the same numbers.

**Ranking (MRR).** The recommender's MRR on the test lookups, with the context the record's other filled fields:

| Split | MRR | Top value right | Most frequent value |
|---|---|---|---|
| Random 85/15 | 0.316 | 0.248 | 0.190 |
| Submission order 85/15 | 0.309 | 0.240 | 0.175 |

The difference, +0.007, has a 95% interval of −0.004 to +0.019 (2,000 bootstrap resamples of the test records): a
random split did not overstate the recommender here.

**Answers at a target precision.** Answers to the 11,347 test lookups, and their precision; ✓ marks a target kept,
✗ a target not held, and no mark a target held but not kept.

| Arm | Target 0.8 | Target 0.9 | Target 0.95 |
|---|---|---|---|
| `recommender-tau-random` | 489 · 0.808 | 160 · 0.825 ✗ | none |
| `recommender-tau-random-online` | 577 · 0.789 | 193 · 0.819 ✗ | none |
| `recommender-tau-time` | 168 · 0.768 | none | none |
| `recommender-tau-time-online` | 215 · 0.809 | none | none |
| `gil` | 1,457 · 0.877 ✓ | 748 · 0.969 ✓ | 698 · 0.976 ✓ |
| `gil-key-fields` | 1,344 · 0.932 ✓ | 1,065 · 0.956 ✓ | 952 · 0.961 |
| `gil-context` | 2,187 · 0.829 ✓ | 1,092 · 0.872 ✗ | 741 · 0.955 |
| `gil-context-key-fields` | 1,739 · 0.915 ✓ | 1,364 · 0.943 ✓ | 1,130 · 0.958 |

"none" means no threshold reached the target on the calibration split, so the arm answered nothing.

- The threshold that broke its promise is the one chosen on a random split: chosen in submission order, the
  recommender's threshold at 0.9 answers nothing rather than answer below the target.
- At 0.9, Gil answers `sex` and `tissue` almost alone (568 and 172 of `gil`'s 748); narrowing the fields that key `sex`
  to `cell_line` and `tissue` raises its answers to 847.
- Learning during the test records is not what separates the two: mined again every 100 settled records, the
  recommender answers 18–28% more at 0.8 and 21% more at 0.9, while Gil's arms answer 2.3 to 3.8 times as many as
  the better online arm at 0.8 and 3.9 to 7.1 times at 0.9.
- At 0.95, where the recommender answers nothing, three of Gil's arms are held but not kept: their precision
  (0.955–0.961) sits on the target, with an interval wide enough to reach below it.
- `gil-context` falls short at 0.9 because values of fields unrelated to the decision became keys: in the training
  records an age written one way appeared with a single cell type, and in the test records with others. Narrowing the
  key fields with `select_key_fields` is what keeps such a field from answering, as `gil-context-key-fields` shows.

## Stronger baselines, and what picking the threshold does

An association-rule recommender from 2019 is a modest opponent, and the table above mixes two things: what proposes a
value, and how its threshold is picked. `baselines.py` separates them, on the same records, split and lookups, each
proposer seeing only the record's other five fields and learning from the test records as they settle:

- **Proposers**: the recommender, mined again every 100 records; `key-mode`, the value most often settled with a field or a
  pair of fields, scored by the lower bound of its share; scikit-learn's random forest and histogram gradient boosting,
  fitted again every 1,500 records; Gil's layers.
- **Thresholds**, all picked from the training records: `split`, the lowest that holds the target on their last 15%; `ltt`,
  Learn then Test on the same 15%, an exact binomial test over 20 candidate scores that assumes no distribution (error
  0.05); `replay`, Gil's, over all of the training records — `select_score_threshold` for the other proposers.

Marks as above.

Target 0.8:

| Proposer | `split` | `ltt` | `replay` |
|---|---|---|---|
| `recommender` | 1,214 · 0.789 | 127 · 0.906 ✓ | 585 · 0.829 |
| `key-mode` | 1,648 · 0.786 | 1,120 · 0.827 ✓ | 874 · 0.939 ✓ |
| `random-forest` | 1,542 · 0.794 | 858 · 0.909 ✓ | 826 · 0.887 ✓ |
| `boosting` | 1,585 · 0.811 | 1,196 · 0.858 ✓ | 902 · 0.902 ✓ |
| `gil` | 2,546 · 0.794 | 1,770 · 0.837 ✓ | 1,457 · 0.877 ✓ |
| `gil-key-fields` | 2,517 · 0.795 | 1,593 · 0.863 ✓ | 1,344 · 0.932 ✓ |

Target 0.9:

| Proposer | `split` | `ltt` | `replay` |
|---|---|---|---|
| `recommender` | 214 · 0.883 | none | 126 · 0.889 |
| `key-mode` | 1,089 · 0.876 ✗ | 734 · 0.929 ✓ | 683 · 0.971 ✓ |
| `random-forest` | 924 · 0.873 ✗ | 300 · 0.957 ✓ | 463 · 0.961 ✓ |
| `boosting` | 1,061 · 0.886 | 768 · 0.956 ✓ | 676 · 0.969 ✓ |
| `gil` | 1,695 · 0.867 ✗ | 910 · 0.915 | 748 · 0.969 ✓ |
| `gil-key-fields` | 1,645 · 0.878 ✗ | 852 · 0.930 ✓ | 1,065 · 0.956 ✓ |

Target 0.95:

| Proposer | `split` | `ltt` | `replay` |
|---|---|---|---|
| `recommender` | 119 · 0.916 | none | 89 · 0.933 |
| `key-mode` | 876 · 0.933 ✗ | 407 · 0.980 ✓ | 641 · 0.973 ✓ |
| `random-forest` | 484 · 0.934 | 149 · 1.000 ✓ | 261 · 1.000 ✓ |
| `boosting` | 822 · 0.943 | 498 · 0.966 | 633 · 0.972 ✓ |
| `gil` | 1,176 · 0.934 ✗ | 567 · 0.966 | 698 · 0.976 ✓ |
| `gil-key-fields` | 1,211 · 0.937 ✗ | 501 · 0.970 ✓ | 952 · 0.961 |

- **Gil does not answer the most at every target.** Among the arms of other proposers that held the target, the one that
  answered most gave 1,648 answers at 0.8, 1,061 at 0.9 and 822 at 0.95; `gil-key-fields` with its replay gave 1,344, 1,065
  and 952: fewer, as many, and more. Those three arms sat just below their targets, inside the interval; Gil's sat above.
- **Picking the threshold on a split is what breaks targets, whatever proposes.** `split` missed the target in 7 of its 18
  arms, Gil's own layers in 4 of 6. `replay` and `ltt` missed none. Replaying cost the other proposers answers and left them
  above the target, as it does Gil.
- **With the threshold picked the same way, by `replay`, Gil's layers answered more**: `gil-key-fields` 1.5 times as many as
  the best other proposer at each of the three targets; without narrowed key fields, 1.6 times at 0.8 and 1.1 times at 0.9
  and 0.95.
- Most answers are of one field, `sex`, for every proposer.

LAFF, the form-filling method whose list of empty values the stream uses, is not in the table because it has nothing
to suggest from here. It learns Bayesian networks by adding the edge that raises the BIC most, starting from none. On
the training records no pair of the six fields raises it — not over all values, nor with only the 200, 100 or 50
commonest kept — so its networks stay without edges. At 20 values a field, some do. Its published results are on whole
submissions, whose records repeat one another; this stream keeps one record of each.

The arms and how they would be read were written down before the test records were scored, with one repair after: the
booster's first settings diverged and answered nothing, and were replaced by the best of six on training records alone.

## Limits

- The classifiers have one setting each, over the five fields as categories. A model that reads the values as text, or one
  tuned further, may do better.
- One package and one dump. The stream is smaller than the one in CEDAR's evaluation (about 21 thousand records against
  157 thousand) and its fields differ (age in place of ethnicity), so the recommender's MRR is lower than published
  there; that it rises with the size of the context matches.
- Keeping one record per submission batch leaves the owner of little use as a key.
- The recommender is a re-implementation, checked against the published source for its score (Jaccard similarity times
  confidence, over every rule whose antecedent shares an item with the context), for dropping zero scores, and for not
  falling back to recommendations without context when none match. It differs where the difference favours it: a value
  takes its best-scoring rule rather than the first found, and the number of recommendations is not capped.
- The contrast at 0.9 — a threshold chosen on a random split falls short, Gil's holds — depends on the target: at 0.8
  the recommender held it as well, and at 0.95 it answered nothing. What holds at all three targets is how many
  lookups each answers at the same target.
- The online recommender mines its rules again every 100 settled test records, not after each one; mining after each
  would only add the records of the last block.
- "Held" is judged by the Wilson interval's upper end, so a target is called held when the answers cannot show it was
  missed; with few answers that is weak evidence. "Kept" asks the opposite, that the answers show it was reached.
