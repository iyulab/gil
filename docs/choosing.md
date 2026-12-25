# Choosing what to trust

How far each layer of the decision core can be trusted is chosen by replaying settled records. The
[README](../README.md#usage) shows the calls; this page says what they choose, what the promise beside an answer means,
and where a replay can mislead. Where each number below was measured, and what of it can be run again, is in
[measurements.md](measurements.md).

A threshold trades precision for coverage — the share of lookups answered, `AnswerRate`, the word selective prediction
and automated coding use. Gil holds the precision (the target, at the bottom of an interval) and reports the coverage
it reaches; "answered n times as often" below compares coverage at the same target.

## When to choose, and what an unanswered attribute says

The right thresholds move as memory grows. Choose them again from time to time — `Stale` says so once the settled
records have grown or shrunk by a tenth — by replaying the saved records. `SelectLayers` chooses both in one replay, in
the order the decider consults the layers: a similar record answers only where no key did, so its threshold is chosen
on those lookups alone. A layer without a `Chosen` threshold should not answer the attribute on its own; its
`MostPrecise` still says how close it came — the best precision it reached on at least `MinimumAnswered` answers — and
`Reach.EffectiveAnswered` how many answers it came to, in the unit the minimum is judged in (a value drawn for a check
weighs more than one, so the raw `Candidates` can pass a minimum the answers do not), so the application can say by how
much the attribute falls short. Leaving an attribute unanswered is not a failure: it
records that what has been settled does not yet decide that attribute, so the person keeps deciding it. A layer starts
answering an attribute once a threshold is chosen for it, and not before.

The attributes left unanswered are also the ones corrected more often later. Replayed through a `Keeper` at a target
of 0.9 that chose its thresholds again as the settled records grew, a value the keeper abstained on was later
corrected 3.51 times as often as one it answered on public vulnerability records (NVD, the first weakness type; 95%
interval 2.01 to 6.15, stratified by code, product and quarter, resting on 12 corrected answers), and 1.70 times as
often on Mozilla's public bug tracker (the first component) once one component, to which a single account filed bugs
that were all moved later, is set aside — kept, the ratio is 0.22. This is a relative risk between two groups on two
public streams, derived from what the sources changed later, not from records people confirmed: an unanswered
attribute is not a wrong one, and the ratio does not say which unanswered record to look at first. The [replication
kit](https://github.com/iyulab/gil-replication/tree/main/abstention-claim) rebuilds the vulnerability-record ratio
exactly from a fresh download and the bug-report ratio approximately, since bug histories keep changing.

## The fewest answers a threshold rests on

`MinimumAnswered`, the fewest answers a threshold may be chosen on, is what keeps an early choice from resting on a
handful of lucky answers. Replaying 21 public coding tasks — device recalls, bug components, patent groups and the
attributes of animal, plant and invertebrate samples — from their first records at a target of 0.8, 30 (the value in
these examples) kept every task that answered more than once at or above the target over its first 500 decisions,
where 20 let two fall below it; 50 also kept the one task that answered only once (and wrongly) from answering, at
half as many answers overall (168 against 333). Do not set it below 30.

## What the promise says

A replay's precision runs over every record it saw, so a layer that did better long ago keeps it high after the layer
has changed, and the threshold was chosen on those very answers, so their precision flatters it — most of all when they
are few. `ThresholdChoice.Promise` answers both. It takes the precision of the answers the threshold gives among the
latest `Replay.RecentRecords` (5,000) records (the whole replay's when those are too few to rest on) and lowers it to the
bottom of its Wilson score interval at one standard error for the answers it rests on, which `PromiseAnswered` reports.
On many answers the two hardly differ; on a few dozen the promise sits several points below.

An interval covers how much a few answers swing, not that the threshold was picked among many for doing well on them. So
the choice is made again along the same history, each time on the records before it, and what the promises it would have
made turned out too high by, on average, comes off the promise (`Optimism`). An attribute answered often loses next to
nothing; one answered on a few records in a hundred can lose several points, and no answer changes. Key attributes
picked on the same records are part of that picking: `SelectKeyFields` counts it, and `SelectLayers` lowers its promise by
it when given `KeyOptimism`, as the example in the [README](../README.md#usage) does. Show `Promise` as the promise —
it is what `Tuning.Promise` records. When `PromiseAnswered` is small, say so beside it: the number is a floor, not a
forecast. One standard error leaves about one chance in six that the precision the threshold holds is below it — a
one-sided 84% bound; `Pooled` holds its pair at 1.645, one-sided 95%.

Replaying three small public forms of about 670 records each — severe injury reports from Texas, fire statistics of
one Korean province and petitions to one Korean city — with thresholds chosen again whenever the records grew by a
tenth, the similar record layer's promise without that lowering ran 9.1 points above what its answers then delivered,
and 1.5 points above with it; the key layer's moved from between 0.1 below and 6.9 above to between 3.5 below and 1.6
above. On the first 5,000 records of Mozilla's bug tracker, where the unlowered promise had already been right, the
lowered one came out 2.4 points below. Over long replays the recent window is what matters: on 80,000 records of the
same tracker, the recent-window promise stayed within half a point of what its answers delivered where the key layer's
whole-replay precision ran 2.5 points high, and on a stretch where that precision had drifted 9.6 points above the
answers it was 2.7 points above. The window is 5,000 records, so on a stream shorter than that the promise is read on
the whole replay and trails a change: in a synthetic log stream of 3,000 records where one template's grade changed at
the 2,000th, the key layer promised 2.2 points more than the next 500 answers kept. Reading it on the latter half of
the replay instead turned that into 6.8 points too few on the 500 after, so the window stays as it is; what moved
first was the state under the changed key (below), whose precision there fell to 0.69 while the attribute's promise
still read 0.91. Neither mends a threshold chosen on the wrong lookups: a similar record threshold chosen apart from
the key layer is chosen on lookups the key layer will take, and on the same tracker promised 0.6 points more than it
kept, which is why `SelectLayers` chooses both in one replay. For the key layer, `ThresholdReplay.Keys` says, under
each key that backed a best value, how many lookups it had, how many the chosen threshold answered and how precise
those were (weighted, as checks are), and whether it answers under that key now (`KeyState`) — what an application
checking its answers reads to decide how often to check each key. A key reads as keys compare values — `template: t07`
for a value settled as `T07` (see [text-normalization.md](text-normalization.md)). That policy stays the
application's: a key answered rightly many times may be checked less often, as long as the probability of each draw is
still fixed before it.

## Which target to ask for

Which target to ask for (`TargetPrecision`) is yours to set, and it follows from what a wrong answer costs. Count a
value a person enters with no answer shown as 1, a right answer as nothing, and a wrong one — noticed, undone and
entered again — as ρ. An answer right with probability p then costs ρ(1 − p) against the 1 of asking, so answering
pays only above a precision of 1 − 1/ρ: 0.5 where a wrong value costs two entries, 0.8 at five, 0.9 at ten, 0.95 at
twenty. Below that line a threshold that keeps its promise still loses — each answer it adds costs more than it saves.
Replaying the BioSample records of the README's table with costs counted this way, thresholds chosen for 0.8 answered
right 0.88 of the time — a loss once a wrong value costs ten entries; chosen for a target at or above 1 − 1/ρ, they
cost less than asking at every ρ from 2 to 20. When you do not know ρ, time how long undoing a wrong value takes
against entering one.

## Every band, or all the answers together

A target can be read two ways. By default (`ThresholdRule.EveryBand`) each layer's threshold is the lowest down to
which every band of its answers meets the target, so no band of weak answers rides on good ones above it — a floor
under every kind of answer. When the target is a share of all the attribute's answers instead, ask for
`ThresholdRule.Pooled`: it chooses the two thresholds together, as the pair that answers the most of the attribute's
latest `Replay.PooledRecentLookups` lookups while the precision of all those answers taken together stays at or above
the target at the bottom of its Wilson interval at `Replay.PooledStandardErrors` (1.645) standard errors. Where the
attribute's thresholds as they stand would have answered fewer than `Replay.PooledRecentAnswers` of those lookups, it
reaches further back. In seven forward replays on six collections — medical device product codes, bug components,
patent groups and the attributes of three kinds of biological samples — each on records the rule was not tuned on, it
kept a 0.8 target every time and answered 1.10–1.80 times as often as `EveryBand` (1.59 in the middle); holding the
bound at one standard error instead broke the target on an attribute answered a few hundred times. Re-chosen by a
`Keeper` as records arrived, on public food inspections and medical device event reports at a 0.9 target,
`EveryBand`'s answers were 0.98 right — a floor under every band leaves the whole well above the target — and `Pooled`
answered 1.25 and 1.65 times as often, 0.92 right. It sets no floor under a band of weak answers, and that has a
price: beside it the realized-precision watch (`SelectionOptions.WatchRealized`, off by default) raised false alarms
where `EveryBand` raised none — 21 across thirteen public streams against none, and 5 against 1 on device recalls,
which the watch was not set on — and on four of the thirteen the answers came out between 0.89 and 0.90 right at a 0.9
target. Ask for `Pooled` for the target on all answers together, not as a safer default; do not run the watch's
default margin beside it. Each layer's `Chosen` still reports that layer's own precision and `Promise` (one standard
error, its own answers); the bound the pair was chosen under is on the answers together, and is the one to show:

```csharp
var pooled = Replay.SelectLayers(schema, "team", saved, options with { TargetPrecision = 0.8, Rule = ThresholdRule.Pooled });
```

The bound is on the answers together, not on any group of them. In a public bug tracker, on the bugs a deployed
component classifier had moved out of triage — harder than the rest — `Pooled` answered a quarter at 0.77 and
`EveryBand` a tenth at 0.90, against the classifier's 0.70. Split by who sent the records in — the recalling firm, the
bug's reporter, the hospital — on three public collections, `Pooled` placed 8%, 8% and 22% of its answers with senders
whose own precision was below the target beyond doubt (the top of a 95% Wilson interval under 0.8), and `EveryBand`
none. `EveryBand` does not look at the sender, though: when one sender's own settlements are less reliable than the
others', it answers below the target for that sender too. If you read a promise per customer or per site, choose
`EveryBand`, and count `Usage.Count` over each sender's records to see it hold.

## Which settlements to count

A value a person accepted with the answer in view may be right because it was answered. A value the application filled
was never checked. To know how right a layer is on its own, count only the settlements that saw no answer. Every record
is still replayed into memory; only the lookups counted change. A record that does not say how an attribute was settled
is counted only when `Counting` is left out:

```csharp
var unprompted = Replay.SelectLayers(schema, "team", saved, options with { Counting = [SettlementKind.Enter] });
```

History loaded in bulk from an existing database has its own lever (experimental, `GIL0016`). Such records share one
settlement time, so they have no order to replay, and they say nothing about how the layers do on live records. Give them
one `Record.Batch` and name it in `SelectionOptions.UncountedBatches`: memory learns them like any other settlement, and
thresholds and promises are chosen on the records settled since. It is where a record came from, not how it was settled,
so `Counting` is untouched and live records settled the same way still count. Set it before the first record goes into a
`Keeper`. (Python: `uncounted_batches=` on `select_layers`, `select_key_fields`, `select_coarse` and `Keeper`; Rust:
`Choice::uncounted_batches`, `Keep::uncounted_batches`.) Settling the import as a kind `Counting` leaves out does the
same for the lookups but takes that kind away from live records, and `Fill` teaches memory nothing.

Settlements that saw no answer are not a sample of the answers, though. Where the application shows every answer it
has, they are the records the thresholds did not answer, so a promise counted on them speaks of the records just below
the thresholds. Replaying two public streams that way, the thresholds stayed close to where counting every settlement
put them, but on device event reports the promise fell from 0.98 to 0.90 while the answers were 0.98 right; on food
inspections it moved less than a point. To know how right the answers themselves are, have a few drawn at random
settled again without the answer in view (`SettlementKind.Check`, below). Counting the settlements that saw an answer
leans the other way: if people keep a wrong answer they see one time in three, a layer that is 0.90 right reads 0.93.
What people keep is also remembered, so a wrong value kept can come back as the next answer. Replaying food
inspections and emergency-room injury records as if people kept a wrong answer one time in three, at a target of 0.9
and counting every settlement, the promise ended 0.3 and 0.8 points above what was right, and at most one remembered
value in 200 was wrong: thresholds that keep the answers right leave little that is wrong for people to keep.

## Values the application fills, and checking them

A value settled as `Fill` stays in the record, but memory does not learn it and choosing thresholds does not ask about
it. Remembered, an answer's own value would come back as evidence for itself. Replaying Mozilla's bug tracker with
nine in ten trusted answers filled, a replay that learned from them promised 0.97 where 0.73 was right. Learning only
from what a person settled kept the promise within 3 points of what was right.

An application that fills values on its own still needs some of them checked, or nothing tells it when the fills go
wrong. Draw the decisions to check at random, with a probability fixed before the draw — the same for every decision
unless some keys need watching more closely — and have someone settle the attribute again without seeing the filled
value: `SettlementKind.Check`, with the probability. Memory learns the checked value in place of the filled one, and
choosing thresholds counts each check as one ÷ its probability decisions, the filled decisions it was drawn from, so
checking some keys more often does not tilt the promise toward them. Name `SettlementKind.Check` in `Counting` beside
the kinds a person settles. A decision picked because it looked doubtful has no such probability and is not a check:
counted as one, it would lean the promise toward the doubtful ones. Settle it as `SettlementKind.Picked`: memory learns
the value, and neither choosing thresholds nor the realized precision counts it, whatever `Counting` says, while
`Usage.Count` reports the picked decisions apart (`Picked`, and against the answer the record keeps, `PickedJudged` and
`PickedRight`). Few checks weigh much but say little, so the fewest
answers a threshold must rest on is held to their effective number (`ThresholdChoice.EffectiveAnswered`).

```csharp
ticket.Settle(decider, "team", SettlementKind.Check, DateTimeOffset.UtcNow, value: "network", probability: 0.05);
var checkedLayers = Replay.SelectLayers(schema, "team", saved, options with { Counting = [SettlementKind.Enter, SettlementKind.Check] });
```

The check is a second settlement of the same attribute in the same open record, after the fill; the snapshot then
keeps the checked value, its kind and its probability (`Record.Probabilities`). Replaying Mozilla's bug tracker with
nine in ten trusted answers filled and the tenth checked, counting the checks by their weight left the promise 1.8
points above what was right, where counting them once left it 2.8 above. Weighting makes the promise honest rather
than generous: the answers there had been doing worse than promised, so thresholds rose and about 8% fewer answers
were right. In the same tracker, values a machine filled were changed by a person within 30 days 26% of the time,
values a person chose 7%. Within the same component the gap grows rather than shrinks — the machine's values were
changed 4.8 times as often as people's (3.5 to 6.7), so they are wrong more often, not merely placed where values
move. Filled values need the checking.

## Values that must not be missed

Some values must not be missed: answering a dangerous grade as a harmless one costs far more than asking. A threshold
cannot hold such a value back where it is rare — a key under which it was settled once among hundreds of other values
still scores its usual value high. Name those values in `AttributeDefinition.MustCatch` (an attribute that takes one
value), and once one of them has been settled under a key the record has, no layer answers the attribute for that
record — neither the key layer nor a similar record, whose neighbours rarely include the value that is rare under the
key — and its coarse level is not offered. Its values under such a key are still offered, as guesses. Keyed by an
attribute drawn from many unrelated values (a host, a user), one such value settled under each soon holds back every
record, so key the attribute by what decides it (`KeyFields`, below). Replaying system logs, public ones and a
synthetic set, whose risk grade a model had judged, naming grades 3 and above cut the lines graded 3 or more that were
answered below 3 from 2 to 1 of 1,425, while keeping 81% of the lines the key layer answered. It reaches only keys
where such a value was already settled: the first one under a key is caught only if someone checks the answer, so it
does not replace checking.

## What a replay can overstate: arrival order and batches

The replay looks each attribute up with the values that had arrived before it was settled — what its last answer was
made from. `Snapshot()` records that order in `Record.Arrival`; save it with the record. Without it, observed values
count as there from the start and decided attributes as settled in the schema's order. Even so, the precision a replay
reports can be optimistic. `TargetPrecision` is checked on the records the threshold is chosen on. Where settled
records come in batches — several at once from one source, alike in their observed values — whether a near-identical
record's value is right tends to hold or fail for the whole batch. The replay then sees fewer independent cases than
it counts. Key layer thresholds chosen once for a target of 0.8 on the first forty thousand records of Mozilla's bug
tracker answered right 0.85 of the time on the forty thousand that followed, and, chosen on the first ten thousand of
a smaller stream of invertebrate sample records, 0.82 to 0.91 of the time for its six attributes. Version 0.6.0, on
animal and plant sample records, saw 0.63 to 0.74 at 0.8 and 0.64 to 0.72 at 0.7; wider statistical margins did not
close that gap. To know the precision an attribute actually delivers, check it on your own records: choose on those
settled up to a date and count the answers on those settled after it. Where you know which records came in one batch,
the optimism the batches add can be counted without waiting: name it in `Record.Batch`, and a layers selection reports
in `LayerThresholds.Batches` the precision of thresholds chosen on half of the latest batches and counted on the other
half (`AcrossBatches`), the same split by record (`AcrossRecords`), and how many answers a batch holds and how much
they are right or wrong together (`BatchSize`, `Correlation`, `DesignEffect`). On a month of public medical device
event reports, which manufacturers send many at a time, the precision of thresholds chosen for 0.8, counted on the
records they were chosen on, was 1.9 points above what the reports that followed got; counted across halves of the
batches it was 0.1 points above, and across halves of the records, batch mates split between them, still 1.7. That is
right on average only: the reports between two choices, a few batches each, came out anywhere from 0.64 to 0.89.
Batches add optimism only when they are large and the records of one batch tend to be right or wrong together. On two
years of public food inspection records, where one inspection settles several different violations, they do not:
halves of the batches and halves of the records gave the same count, both 1.5 points above what followed, and the
count on the records chosen on was closest, 0.2 points above. On two years of public vehicle complaints, batched by
model, model year and week received, batch mates are right or wrong together about as much as the device reports are,
but a batch holds three complaints or so: halves of the batches and halves of the records again agreed within a tenth
of a point. Read `AcrossBatches` as the promise only where `AcrossRecords` stands above it and the design effect is
well above one; elsewhere the promise is the closer count.

A promise bounds all the answers its thresholds give; it says nothing apart about a batch's first record, answered
before any of its mates is settled, and `Batches` does not see it either. Where a batch's records come from one source at
once and show nearly the same things, the first one has nothing in memory to go on: on the device event reports its
answers fell below the promise by 5.0 and 2.6 points in two quarters, while on the food inspections and vehicle
complaints they held it. If a new batch's first record matters, count its answers apart with `Usage` over its records.

## When the code lists change

When a form's code lists change meaning — a code renumbered, two merged, one split — a memory carried across answers
with codes whose meaning changed, and a promise chosen on the old edition does not hold on the new. Name the edition in
`Record.FormVersion` and start a new `Keeper` and `Decider` from the records of the new edition. On public food inspections across a revision that
renumbered the violation codes, a memory carried over promised 0.94 for the first thousand records after it and was 0.44
right, and 120,000 records later still answered 0.52 of lookups against 0.81 for one started anew; on public workplace
injury reports across a classification edition that replaced the injury codes, a memory carried over promised 0.87 for
the first thousand records and was 0.01 right, and 23 months later still answered 0.005 of lookups against 0.08 for one
started anew; on public injury reports across an edition that changed no code, starting anew answered 0.63 times as many
over the first five thousand. Start anew only when a value comes to mean something else.

When nobody names the edition, the settlements still show it: the memory answers with codes whose meaning changed, and
the answers come back corrected. Set `SelectionOptions.WatchRealized` for the `Keeper` (experimental, `GIL0010`) and
`Keeper.Stale()` says so before any other reason — `Stale.Realized` names the attribute when, of its last 100 answers
whose rightness came back (accepted, corrected, or checked against the answer in view), fewer were right than the target
less 0.15. Without a `Keeper`, `Keeper.StaleRealized(schema, attribute, records, target)` says the same of one attribute
from the settled records alone. It needs the settlement kinds; records settled with none, or filled by the host, leave it silent. Choosing
again does not mend a revision: start a keeper on the new edition's records. On public food inspections and public workplace injury reports, a
window of 100 at a target of 0.9 fell under 0.75 within 54 and 163 records of the revision, with no new edition started; on
thirteen public streams with no revision it never did, though three of them say little: one gave it no answers and two fewer than 1,000. On public device recalls with no revision it said so once, on a nine-day run of recalls from one firm that the memory answered wrongly; look at what the window holds before starting anew.

Answers never offer a value no record settled yet, so where new values keep coming fewer records are answered. That can keep
the average, not every value: a record whose right value is new is answered less often, but the answers it does get are
nearly all older values, and wrong, until the memory has learned the new one. Where a revision brings values in and lets
others go over months, the average can hold all the while and the watch above, which reads the average, says nothing.
`Keeper.RealizedValues(schema, attribute, records)` (experimental, `GIL0010`) splits the last answers by the value
settled: how many of a value's last 30 were right, the answer most often given in its place, and how many records were
settled before and since the value was first used. An answer kept without its settlement kind is only counted
(`Unjudged`), never taken as right. The list is for reading, not an alarm: an attribute's rare values are often answered
with its common ones in ordinary times too. When you know which values are going out, show no answer that gives one of
them until they are gone; it costs right answers as well. Do not name the incoming values as values to catch
(`MustCatch`): each one settled holds back every later record under the same key, and soon little is answered.

## A record that arrives again

Settle a record that arrives again — a retransmission, a re-save — under the same record id. The memories keep one
version per id, and the replay asks a record settled again without its earlier version. Under a new id the copy is new
evidence: copies answer each other in the replay, and the threshold promises far more than other records get.
Replaying public plant sample records with about half of them made to arrive twice, copies under new ids made the key
layer answer six times as often with 0.67 right against a promise of 0.91; under the same ids, it answered as if no
copy had arrived.

## The similar record layer

The two layers answer different kinds of records. The key layer answers where a value the record already has decides
the attribute. The similar record layer answers the rest, which are harder. A schema whose decided attributes rest
only on observed attributes (`DependsOn` naming observed attributes alone) gets most of its answers from similar
records. In a replay of public animal sample records with the nearest record deciding alone, that layer's answers were
right about seven times in ten at most, even among the most similar records: records whose observed values read almost
the same had different settled values. Thresholds chosen there for a target of 0.8 delivered 0.66 to 0.72 on the
records that followed. Where settled records come in batches that share their observed values, expect the similar
record layer to fall short of a high target, and read even `MostPrecise` as optimistic: it is measured on the same
records it was chosen on.

The similar record layer lets the nearest `SimilarVotes` records vote — ten by default. Each votes for its settled
value with its similarity; the value with the most weight is the candidate, and its score is the vote's margin: the
winner's weight less the runner-up's, over all the weight cast, from 0 for a tie to 1 when every voter agrees. That
score is what `MemoryThreshold` is compared with, so a near record that its neighbours contradict is not trusted on
its similarity alone. Only records whose value lies in the attribute's domain vote. Replaying Mozilla's bug tracker
with thresholds chosen for a precision of 0.8, ten voters answered 1.8 times as many records right as the nearest
record alone, at a higher precision (0.89 against 0.83). `SimilarVotes = 1` lets the nearest record decide alone on
its similarity, as before 0.16.0. Choose `MemoryThreshold` again after changing it.

The margin says how far the neighbours agree, not how closely they resemble the record being answered. A record
written in words no settled record uses still has nearest records — ones that share only an opening phrase or another
attribute — and they can agree. A threshold chosen by replaying records written the usual way never saw such a record,
and when that replay was right every time it chooses a threshold low enough to let them through. So the replay also
chooses a floor: of the answers at or above the threshold, the similarity of the nearest record voting for the answer
that only a hundredth of them fell below. Set it as `MemoryFloor` with the threshold (`SimilarityFloor` of the memory
layer's `Chosen`, as above); below it the vote is offered as a guess. In a synthetic stream where every settled record
used the same words for each topic, ten voters with the threshold alone answered about half of records reworded in
other words wrongly, and none with the floor. Replaying the same tracker with records stripped of their free text or
of its topic words, the floor cost under one percent of the answers to records written the usual way and answered no
more of the stripped ones wrongly. With a single voter the threshold already is a similarity, and no floor is chosen.

## Key attributes

Which attributes key a decided attribute matters most when it has many values. An attribute that rarely decides it
still adds to the score of the values settled alongside its own: a value drawn from many, each seen only a few times —
a model number, say — lends a few wrong values most of their strength and pushes them above the right one. Name the
attributes that decide it in `KeyFields`. To find them in the saved records, replay the key layer with
`Replay.SelectKeyFields`, as the example in the [README](../README.md#usage) does. It weighs a set of attributes by
what its key layer gains at the target precision — the right answers less the target times the answers, the amount the
threshold itself is chosen to make largest — so an answer counts only by how far it is right beyond the target. It
tries each attribute the decided one rests on alone, adds them in order of that gain while each addition gains more,
and names a set only if it gains more than every attribute together; otherwise `KeyFields` comes back null. Where the
attribute names values in `MustCatch`, a set that misses more of them in the replay than every attribute together is
never named, whatever it gains. Fewer keys still hold fewer records back, and `Catching` says how many of the answers
went to records every attribute together would have held back (`Released`), and how many missed such a value
(`Missed`). Counting answers alone would drop an attribute that names the very thing the record describes (a customer,
a site, a piece of equipment): alone it answers only where that thing comes again, so a broad attribute answers more
often — and wrongly on exactly those. Then choose the thresholds again with the attributes it named, since a narrower
set changes the scores. It costs one replay per attribute tried and one per addition.

`KeyFields` narrows the key layer only. The similar record layer still reads every attribute the decided one rests on
(`DependsOn`): matching a whole record discounts a line that does not decide the attribute rather than counting it,
and cut down to an attribute or two the lookups read alike. Replaying Mozilla's bug tracker with both layers on,
resting a component attribute on the one attribute the key layer chose (`DependsOn`) answered half as often; keying it
by that attribute (`KeyFields`) answered rightly 1.02 times as often as every attribute, on the same records at the
same target. The key layer took more of the answers and the similar record layer fewer, so precision moved from 0.89
to 0.88 — above the target of 0.8, which is what the thresholds promise.

Give each fact once. The key layer adds up the strengths its attributes lend a value, so an attribute that repeats
another — a code and its name, an id and a label that always go together — counts the same evidence twice and moves how
often the key layer answers; the replay still holds the promise. On public device event reports, repeating the brand
attribute had the key layer answer 1.08 times as often; on public workplace injury reports, repeating the employer
attribute had it answer 0.39 times as often, and the attribute answered 0.55 times as often in all, at 0.92 either way.
Leave a repeating attribute out of `KeyFields`.

How far a key seen only a few times is trusted depends on its attribute. A value's strength under a key is its weighted
count there over the key's weighted total plus a concentration, 1 unless set: a key seen once lends its value half its
strength, whatever attribute it comes from. An attribute that names the very thing the decided one describes — a
reference to another form's record, an equipment or customer number — keeps the value its keys were first seen with,
so a key of it seen once is as good as settled; a broad attribute whose keys mix values deserves less than half. Choose
a concentration for each attribute from the saved records with `Replay.SelectKeyConcentrations`. It replays them in the
order they were settled and asks, before each, how often a key seen before brought a value new to it; the
concentration under which that was likeliest is the attribute's. Two predictions from a key seen once are counted for
every attribute besides, so an attribute whose keys were seldom seen again stays near 1. Set them as
`KeyConcentrations`, after `KeyFields`, then choose the thresholds again, since the scores move:

```csharp
var concentrations = Replay.SelectKeyConcentrations(schema, "team", saved);
```

Replaying a year of public food inspections of one area (701 inspections, 382 establishments), where a risk level is
set per establishment and an inspection's kind is drawn from a few, the establishment attribute came out at 0.004 and
the kind at 0.23. Of the 319 inspections of an establishment inspected before, the key layer had answered 291 — 12
wrongly, following the kind against the establishment's own record — and abstained on 28; with the concentrations it
answered 313, all right, and abstained on 6. Establishments seen for the first time were answered as before (270 at
0.92, then 266 at 0.92). On Mozilla's bug tracker, where no attribute names what is decided, the concentrations ranged
from 0.2 to 5 and the answers given rightly moved by −0.2% to +0.2%, every threshold keeping its target.

A concentration near zero is also what an attribute gets when it was written from the decided value itself — a copy of
it, an identifier assigned to each value — and such an attribute may not be there yet while the record is being filled
in. With attributes like these planted beside the decided attribute of six streams of settled records, a copy and an
identifier per value came out below 0.001 in every stream, and none of the 129 attributes the records really had came
out below 0.14. Before trusting an attribute whose concentration is under 0.01, check that it is there when an answer
is asked for, as an establishment is; if it is filled only once the decided attribute is settled, save
`Record.Arrival`, so the replay looks the attribute up without it. An attribute computed from the decided value that
folds several values into one code reads to the replay as strong evidence and comes out like any other: only `Arrival`
keeps it out.

## Values another form has settled

When another form has already settled the same subject — the same order, case or applicant — give its settled values
to this schema as observed attributes. The key layer learns from the settled records which of their values go with
which of this attribute's, and the similar record layer reads them as evidence; the two forms' values need not map one
to one. Replaying Korean patents classified under two schemes, with the class one scheme had settled given as an
observed attribute of the other, the attribute was answered rightly 1.8 times as often on the records that followed,
at the same precision (0.86); the same values shuffled between records answered no more often than without them. Only
a value the other form has settled is evidence: one still open there may change.

## Coarse classes

Where an attribute's values name their class in their leading characters — the chapter of a fault code, the class of a
patent classification, the group of a product code — a value the layers cannot answer can often still be given its
class. Set `AttributeDefinition.Coarse` to a `CoarseLevel` with the prefix length, and when no layer answers the value
`Answer.Coarse` offers a prefix: the one the values under the record's keys back by their summed scores, else the one
the similar records vote for. It is trusted at the level's own thresholds, chosen after the attribute's with
`Replay.SelectCoarse` on the lookups the value layers leave, and is a guess otherwise. It never enters `Candidates`,
which hold settled values only. The class is worth what follows from it — routing, a reviewer, a section of the form —
more than typing: a right two-character chapter saves one keystroke of four. Replaying Korean patents with thresholds
chosen on the first ten thousand, the class of the patent classification was trusted for 10% of the patents whose
group went unanswered at a target of 0.8, and was right for 85% of them.

Where a value's class is not in its characters but in a table — the panel that reviews a device code, the category of
a product — give the table instead, value to class. The values stay as they were settled and the classes are read off
them, so the table can change without settling anything again. A value the table does not list is a class of its own,
so list every value — those without a known class under a class named for them:

```csharp
var panel = new CoarseLevel(new Dictionary<string, string> { ["network"] = "infrastructure", ["payments"] = "finance" });
using var grouped = new Schema(schema.Name, schema.Attributes.Select(a => a.Name != "team" ? a : a with { Coarse = panel }));
var coarse = Replay.SelectCoarse(grouped, "team", saved, options);
```

Replaying public medical device recall records with the review panel of each product code from the public
classification table — 19 panels — the panel was trusted for 54% of the records whose code went unanswered at 0.8, and
was right for 90% of them; the code's own first letter, as a prefix, managed 9%.

## After an upgrade

A chosen threshold also holds only for the version of the core that chose it. A threshold rests on how a layer scores
its candidates and on what the replay asks, and a release may change either. A `Tuning` records the version that chose
it, and `Stale` returns `Stale.Version` under any other — choose again then. What an upgrade moves can be counted
before you take it. Replay your saved records once with each version — two small programs that differ only in the
version of the `Gil` package — choosing thresholds on the earlier records and asking for each later one before putting
it into memory, and write down each answer's first candidate, whether it was answered and its coarse class. Compare
the two lists record by record. A release marked **Breaking** changes a contract, not necessarily your answers:
replaying public medical device recalls (ten thousand answers after ten thousand to choose from), 0.21.0, 0.22.0,
0.23.0 and 0.24.0 answered every one the same way. Choosing again after an upgrade is still the rule; the count says
what it will move.

## While a person types

When a person starts typing into a decided attribute, ask again with what has been typed rather than dropping the
answer: `AnswerPartial(decider, attribute, typed)` answers that attribute alone. Typing changes no other attribute's
answer, and where each attribute looks up similar records, answering the whole record again at every pause repeats
every lookup. The attribute stays open, and its answer offers only values that begin with the text (ignoring case;
Korean by keystrokes, so a syllable still being composed begins the values it leads to). Only the key layer answers
then, held to a threshold for that many characters typed, `TypedKeyThresholds`; a value trusted with fewer characters
typed, or before typing, stays trusted while the text still leads to it, so typing on never withdraws it. A person
types only where the answer before did not do, and the records left are the harder ones, so a threshold chosen on every
record promises more than it keeps there. Choose the typed thresholds with the key attributes: give `SelectKeyFields` a
`TypedLongest`, and each set of attributes is counted by its answers before typing and while typing up to that many
characters together — the attributes that decide an attribute before typing can blur it once a prefix has narrowed its
values — and `Typed` brings the thresholds for the choice, each length's chosen on the records typed that far that the
key threshold did not already answer rightly:

```csharp
var typing = Replay.SelectKeyFields(schema, "team", saved, options with { TypedLongest = 3 });
var typedThresholds = typing.Typed?.Thresholds;   // TypedKeyThresholds, beside KeyFields and KeyThreshold
var whileTyping = ticket.AnswerPartial(decider, "team", "ne");
```

Replaying public plant sample records with typed thresholds chosen on the first half, the first typed character was
where most of the gain lay: the decided attributes of the second half were answered rightly about thirteen times as
often as before typing, at a precision of 0.86 against a target of 0.8 — a value kept while typing on counts once, so
record feedback once per value, not once per question — and a person was spared 9% of the characters of the settled
values, against 1% before. A person who types on without looking saw no trusted value withdrawn. A screen that shows a
list rather than one value can instead keep the candidates that begin with the typed text: with twenty candidates,
filtering by the typed text saved about half of the keystrokes, against about a third when the list was shown once and
not filtered.

## Attributes that take several values

A decided attribute can take several values — tags, the topics a record covers, the answers to a multiple-choice
question. Mark it `Multiple`; its values are settled as a set (`SettlementKind.Set`), in `Record.Sets` rather than
`Values`, and order carries no meaning. Each value is remembered and answered on its own, so several candidates can
each be trusted against `KeyThreshold`, and the values a person has already chosen are evidence for the rest. An open
record keeps such an attribute open after it is settled and goes on answering the remaining values. The similar record
layer does not answer it, so it takes no `MemoryThreshold` and `SelectLayers` does not take it: its key threshold is
the one the key layer's replay in `Replay.SelectKeyFields` chose (`Chosen.Chosen?.Threshold`, with the key attributes
it names), which replays each record as values are picked one after another. A value that has a main one among several
is better a second, single-valued attribute that takes its candidates from the set (`CandidatesFrom`): once the
record's values are chosen, the main one is offered only among them. The same holds for any attribute whose values
depend on another's, such as a subcategory within its category; while the other attribute is empty, nothing is
narrowed. Replaying a collection of Korean patents, each classified into one or more of 37 technology classes, with
one class of a record chosen, using the chosen class as evidence put a remaining class first slightly more often (0.46
against 0.44) and trusted about one and a half times as many of the remaining classes at the same precision (0.79
against a target of 0.8).

## A judge outside Gil

Experimental, `GIL0014`. Any judge that gives a score — a model, a rule — can have a threshold
chosen the way a memory layer's is, from nothing but its scores and what people settled. Pass
`Replay.SelectScoreThreshold(decisions, options)` a list of `ScoredDecision`s — an id, when the case was settled, the
judge's `Score` for its best value (null when it gave none), whether that value was the settled one (`Right`) and a
`Weight` (1, or one over the draw probability of a checked case) — and read the same `ThresholdReplay` a memory layer
gets: the lowest score down to which every band of answers met the target, the answer rate, and the `Promise`. Admit the
judge's answers as trusted at or above `Chosen.Threshold` and show the promise beside them; `Chosen` is null when no
threshold stands. Only the target precision and the fewest answers of the options are read, and only "a higher score is
surer" is assumed of the score. It does not choose how often to check the judge or where to send what it will not answer. A saved record can keep the
judge's score beside the answer a person saw (`Record.Scores`), and `Replay.ScoredDecisions(records, attribute)` reads
such records into the decisions. A system's own records hold no score below the threshold it runs on, so a threshold
chosen from them can stay or rise but not go lower: keep the judge's candidate and score on a sample of the cases it gave
below the threshold too (settled by a person who saw it, or drawn as checks with their probability).

## A judge where a value to catch holds a record back

Experimental, `GIL0017`. Once a value named in `MustCatch` was settled under a record's key, no memory answers that
record, and by default no judge is asked either: such records go to a person. Where a key's values are mixed, though,
only the content of the record tells them apart, and a judge that reads it can. Set `AskWhenCaught` on the attribute
and a held record's answer (`Answer.Caught`) lists `NeedsExternal` like a record no memory knows; a trusted judgement
then answers it. Trust it there at a threshold of its own: `Replay.SelectHeldThreshold(mustCatch, decisions, options,
missCeiling)` takes the judge's decisions on held records — the value it gave and the value settled (`JudgedDecision`;
`Replay.HeldDecisions` reads them from records that keep the judge's score) — and gives the lowest score that keeps
both the target precision and the ceiling on misses: of the cases settled with a value to catch, the share answered
with another value, judged at the upper end of its interval. With none missed, a ceiling of 0.05 still takes 52 such
cases. `Chosen` is null when either does not stand; leave those records to a person. Set the ceiling from how often a
person settling the same cases misses — the records do not say. Replaying five public record streams — food
inspections, device event reports, emergency-room injuries, workplace injuries and vehicle complaints — with a text
classifier as the judge and a ceiling of 0.05, the answers kept it in the three streams where more than a handful were
given (missing 0.7%, 0% and 0%), answering 79%, 8% and 3% of the held records; in the other two the judge was not sure
enough to answer. In one of the three, precision alone — 0.97 — would have let 13% of the values to catch through.

## Asking first

Experimental, `GIL0005`. When no layer answers a decided attribute, one more observed value from the person — the
component a ticket is about, the part a fault was found on — may let one answer, or a class be trusted. Asking every
time costs every one of those values typed. `AskPlanner` learns from settled records in settlement order (`Learn`)
what asking each attribute gained per character, and advises an open record within a budget (`Advise`). Replaying a
public stream of medical device recalls (asking for the recalling firm to answer the product code, ten thousand
records after thirty thousand) with a budget of 0.49, advice spent 49% of the typing and gained 0.032 per record — 60%
of what asking every time gained.