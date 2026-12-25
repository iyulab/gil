# Using the decision core

The [README](../README.md#usage) starts the loop: a schema, a decider, an open record, thresholds chosen by replay and a
keeper. This page goes on from there; the names (`schema`, `ticket`, `team`, `saved`, `tuning`) are its.

## A judge of your own

When neither memory has evidence for an attribute, its answer's `NeedsExternal` lists the values a judgement outside the
core would read. `AnswerAsync` asks an `IExternalJudge` — a model, a rule engine, a service — for each of them and puts
what it ranks into the answers. `ResolverJudge` (`Gil.Tree`, `GIL0001`) is the [tree judgment path](tree.md) as one:

```csharp
var judge = new ResolverJudge(resolver, new Dictionary<string, TaskDefinition> { ["team"] = task });
var judged = await ticket.AnswerAsync(decider, judge);
```

Any judge is a class with one method that ranks the values from the evidence it is given — best first, empty to abstain.
This one is a keyword rule; a model or a service takes the same place. Ask Gil first and call the judge only for an answer
that asks for one, and when the judge throws or its token runs out keep the answer Gil already gave — `AnswerAsync`
passes the judge's exception on:

```csharp
using Gil;

sealed class KeywordJudge : IExternalJudge
{
    static readonly Dictionary<string, string> Rules = new() { ["refund"] = "billing", ["invoice"] = "billing" };

    public ValueTask<IReadOnlyList<ExternalCandidate>> JudgeAsync(
        AttributeDefinition attribute, IReadOnlyList<ObservedValue> evidence, CancellationToken cancellationToken)
    {
        var text = string.Join(' ', evidence.Select(e => e.Value)).ToLowerInvariant();
        IReadOnlyList<ExternalCandidate> ranked = Rules.Where(r => text.Contains(r.Key)).Select(r => r.Value).Distinct()
            .Select(category => new ExternalCandidate(category, 1.0, true)).ToList();
        return ValueTask.FromResult(ranked);
    }
}

// `inbox` has an observed "text" and a decided "category"; `decider` has learned the settled records of other categories.
var answer = ticket.Observe(decider, "text", "a refund for the extra charge").Single(a => a.Attribute == "category");
if (!answer.Answered && answer.NeedsExternal is not null)
{
    try
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(2));
        answer = (await ticket.AnswerAsync(decider, new KeywordJudge(), limit.Token)).Single(a => a.Attribute == "category");
    }
    catch (Exception e) when (e is not OutOfMemoryException)
    {
        // the service is down or too slow: `answer` is still Gil's own
    }
}
```

## Keeping the promise beside the answer

`WithLayers` puts the key threshold, the memory threshold and its similarity floor on the attribute, leaving a layer
with no chosen threshold unset (`WithCoarse` does the same for a coarse level). `Promise` records the precision each
chosen threshold promises for the next answers, and `PromiseOf` reads back the one an answer was made under, by the
layer it came from (a coarse class's is `CoarsePromiseOf`, recorded with `PromiseCoarse`). Settle with the answer that was in view and its promise, and the record keeps them — the value
suggested, its layer, its promise (`suggested:` for a value that was not the decider's): `Usage.Count` over the saved
records reports how each attribute's answers fared against the promise, and a reopened record carries them back until
the attribute is settled again:

```csharp
var promise = team.Answered ? tuning.PromiseOf("team", team.Source) : null;
// What was in view goes on the record it is settled on; the saved records are what the counts read.
ticket.Settle(decider, "team", SettlementKind.Accept, DateTimeOffset.UtcNow, value: "network", shown: team, promise: promise);
using var ledger = SettledRecords.From([ticket.Snapshot()]);
var counts = Usage.Count(schema, ledger);
```

## Reading the counts

In the words operations reports use, for an attribute's `AttributeUsage`: the automation rate is `AnswerRate`
(`Answered` ÷ `Decisions`); the error rate of the answers is 1 − `Realized`; the acceptance rate is `Accepted` ÷
`Answered` and the override rate (`Corrected` + `Rejected`) ÷ `Answered`. Acceptance and overrides are read off answers
people saw, which they lean toward; a check counts answers no one saw at their weight, so `Realized` is the one to put
beside `Promise`.

To see whether showing the answer pulls people toward it, set `FirstChecksRealized` — the answers kept from view when
the decision was first settled, unweighted — beside the share of shown answers accepted; `Audits` are later checks of
the settler and are kept apart. Where the promise beside an answer is shown by a random draw (`PromiseShown`),
`PromiseDisplay` gives the accepted and corrected answers with and without it, per draw probability. Counted by period,
pass the records of the decisions first settled in that period, their later audits included — which settlement came
first is read from the records given.

The same quantities go by other names elsewhere. Answering only above a threshold is selective prediction, whose
coverage is the automation rate and whose selective risk is the error rate of the answers. Record linkage and
automated coding in official statistics call the answered share the match rate and send the rest to clerical review
(a clerical referral); a document review that runs a classifier fixes a cutoff score and checks it on a validation
sample. Read across: the target precision is the error tolerance those fields state first, the chosen threshold is
their cutoff, and the replay of settled records is their validation sample.

## Showing how the answers did

When someone else has to see how the automated answers did, the pieces are already there; Gil does not bind them into a
report. The tolerance and the cutoffs are the `Tuning`: `TargetPrecision`, each attribute's chosen thresholds with the
promise each makes, the number of records they were chosen on (`Settled`) and the version that chose them. How the
answers then did is `Usage.Count` over the records settled since — `Realized` beside `Promise`, per attribute. A
hand-checked sample is `Gil.Review`: `ReviewSampler` draws and allocates it across strata, `ReviewEstimator.Estimate`
weights it back to all the answers with an interval, and `ReviewAgreement.Compute` says how far two reviewers of the
same items agree. When a choice stopped standing, `Stale` names the reason (with `WatchRealized`, the attribute whose
recent answers fell below its promise). What Gil does not keep is the history: a `Keeper` holds the current choice, not
when a promise was missed and what was done about it, so a host that must show deviations and corrective actions
records them itself — when it rechose, why, and what changed. Every one of these numbers describes the records it was
counted on. None is a guarantee about the records to come.

## What a keeper replays

A `Keeper` chooses for every decided attribute that takes one value, and for an attribute with a coarse level the level's
thresholds too, on the same replay — as `SelectCoarse` would with the value thresholds just chosen. A record settled out of order, or
one taken out with `Remove(decider, id)`, has the next choice replay from where the records before it ended: the first
time it happens the keeper replays from the start and keeps checkpoints on the way (two to three times the memory of the
replays themselves, measured on a synthetic stream), and from then on a late record costs the replay of the records settled after it, not of all of them. The
choice is the same either way. The decider is another matter: its similar record layer weighs a text by how rare its n-grams are among the texts it remembers, and takes those counts afresh each time that number has moved by a tenth, so one built from the same records in another order, or after a record was removed, scores a little differently. On two public intent sets (MASSIVE in Korean and CLINC150 in English; 8,000 records settled, 4,000 asked, 15% and 40% of the records moved later in the order, and 5% removed, three random draws each) the answer or its value differed on 0.15 to 1.0% of the lookups, and the precision of what it answered moved by 0.03 point or less averaged over the draws and by 0.11 point at most, at 0.92 to 0.97 realized for a target of 0.9. The keeper holds its own copy of what it reads of the records it settles (not the promises, times or settlers in view), so a host that settles them as they
arrive need not keep a list of its own beside it. Nothing is stored outside the process: a keeper made at start-up replays
the saved records once.
