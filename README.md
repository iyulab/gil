# Gil

Lets a decision model work where the choices cannot be written down in advance — a form field whose value is open,
such as a ticket's team or a report's fault code. Gil replays the records people have already settled, in the order
they were settled, to decide how far a suggestion can be trusted and how often a trusted suggestion will be right, and
then counts on the records that follow whether that promise was kept. Its own layers suggest from the values settled
together and from the settled records most like the one being filled, with no model and locally; a judge you plug in —
an embedding model, a classifier, a rule engine — can answer where they have no evidence, and its scores can be given a
threshold the same way (experimental). The library also carries an experimental path that
answers requests in front of an LLM from confirmed answers and one-token judgments; see [Stability](#stability).

**Status: early.** The library is being built from a specification whose behaviour was measured first in a
research harness. Published on NuGet as `Gil`, the decision core — native (Rust) inside, the package carrying its
library for each supported runtime — and, for the experimental path in front of an LLM, `Gil.Tree` with
`Gil.Abstractions` (`Gil.IronHive` and `Gil.Sqlite` stopped at 0.26.0); the API may still change within 0.x —
[CHANGELOG.md](https://github.com/iyulab/gil/blob/main/CHANGELOG.md) lists each change and what to do about it.

## When to use it

Gil is for a form that is filled in again and again — support tickets, service requests, maintenance reports — where
some attributes are typed and others take one of a set of values that the typed ones mostly decide, and where what a
person finally settled is kept. It suggests those decided attributes one at a time:

- **From values settled together**: a value settled alongside the same value of another attribute, weighted toward the
  more recent.
- **From similar settled records**: the nearest settled records vote, compared by their characters with no model.
- **From a judge outside Gil**: where neither has evidence, a model, a rule engine or a service you plug in can answer —
  an embedding model's nearest settled records, for instance — and its scores can have a threshold chosen the same way
  (experimental, `GIL0014`).
- **At a precision you choose**: each layer's threshold is chosen by replaying the saved records, so a suggestion it
  trusts carries the precision the replay saw. What falls short is still offered as an untrusted guess.

A promise is about agreement: of the answers trusted, the share that whoever settles the records will settle the same
way. Where people settle them, that is their judgement. Where a model or a rule settles them, the promise says how often
the answer matches that model or rule, not how often it is correct or a person would agree; say who settled the records
wherever you show the number.

What was measured, and can be run again: on 21,142 public [NCBI BioSample records](https://github.com/iyulab/gil/blob/main/benchmarks/biosample/README.md),
asked for one of six fields given the others, with thresholds chosen on the earlier records and counted on the later ones:

| Target precision | Answered, of 11,347 | Right |
|---|---|---|
| 0.8 | 1,344 | 0.932 |
| 0.9 | 1,065 | 0.956 |
| 0.95 | 952 | 0.961 |

Gradient boosting on the same fields, its threshold picked on a held-out split, answered 1,585, 1,061 and 822, right 0.811,
0.886 and 0.943 of the time. What the replay buys is the target: a threshold picked on a split missed it in 7 of 18 arms
there, the replay's in none, whether Gil's layers or another model proposed the values.
The precision a replay promises can still be optimistic, most of all where settled records arrive in batches.
Measure it on your own saved records before relying on it — [Choosing what to trust](#choosing-what-to-trust)
says how.

A category decided by one piece of text — the team a message goes to, the intent of an utterance — is the same shape;
[sorting text into categories](https://github.com/iyulab/gil/blob/main/bindings/python/README.md#sorting-text-into-categories) shows it.

It is not the right tool for an attribute whose value nothing recorded decides (a new name, a free-text note), for a form
nobody settles (memory then stays empty), or for choosing between models (a router does that).

## Usage

The decision core is the supported surface, and it needs no other package:

```sh
dotnet add package Gil
```

A form is a `Schema`: the attributes a host reads in (`Observed`) and those the decider answers (`Decided`), each with
the settings that govern its answers. A `Decider` holds the memories — values settled together, similar settled
records — and an `OpenRecord` is one record while its values arrive: each change answers again and goes into the
decider's memories.

```csharp
using var schema = new Schema("ticket",
[
    new AttributeDefinition("reporter", AttributeRole.Observed) { UseAsEvidence = false },
    new AttributeDefinition("component", AttributeRole.Observed),
    new AttributeDefinition("summary", AttributeRole.Observed),
    new AttributeDefinition("team", AttributeRole.Decided) { KeyThreshold = 0.6, MemoryThreshold = 0.5 },
    new AttributeDefinition("severity", AttributeRole.Decided) { Candidates = ["low", "medium", "high"], Policy = AttributePolicy.ConfirmRequired },
]);

using var decider = new Decider();
using var saved = SettledRecords.From(savedRecords);   // the records settled so far, in settlement order
decider.Put(schema, saved);

using var ticket = OpenRecord.Open(schema, "t/4", DateTimeOffset.UtcNow);
ticket.Observe(decider, "component", "vpn");
var answers = ticket.Observe(decider, "summary", "vpn drops every ten minutes");
var team = answers.Single(a => a.Attribute == "team");
if (team.Answered && team.Policy == AttributePolicy.Suggest)
{
    // The application puts the value in itself, with no person: the record keeps it, memory does not learn it.
    ticket.Settle(decider, "team", SettlementKind.Fill, DateTimeOffset.UtcNow, value: team.Candidates[0].Value);
}

Record snapshot = ticket.Snapshot();   // keep it; OpenRecord.Reopen(schema, snapshot) carries on from it
```

An answer is `Answered` when its first candidate is trusted at the attribute's thresholds; the other candidates are
offered as untrusted guesses, and each says which layer offered it and what backs it (`Evidence`: the key — with
`KeyEvidence.Record`, the record that settled the value under it last — or the similar record). A person's decision is settled with the kind that says how it was made — `Accept` or `Correct` for
the answer shown, `Enter` with nothing shown, … — and a value the application settled with no person is `Fill`: memory
and the replays treat them differently, and memory learns nothing from a `Fill`. Settled records are kept and read back as
JSON lines (`SettledRecords.FromJsonLines`), one line per settlement, in the form
[docs/settled-records.md](https://github.com/iyulab/gil/blob/main/docs/settled-records.md) specifies; an application can start keeping them before it uses Gil, and
the first thresholds are then chosen from what it kept. `decider.Answer(schema, id, values)` answers
from values alone and writes nothing; `AnswerPartial` answers one attribute while a person types into it.

Where neither memory has evidence, a judge you plug in can answer — a model, a rule engine, a service:
[a judge of your own](https://github.com/iyulab/gil/blob/main/docs/usage.md#a-judge-of-your-own).

How far to trust each layer is chosen by replaying the settled records in settlement order, for the precision you
want. Put the choice on the schema, and keep it as a `Tuning`: at start-up, `Stale` says whether it still stands — the
same core version, the same settings it rests on, the same settings it was asked with (the options you pass to
`Capture` and `Stale`), about as many records and about as many counted settlements of each attribute
(`SettledCounts.Count`) — and `Apply` puts it back.

```csharp
var options = new SelectionOptions(TargetPrecision: 0.9, MinimumAnswered: 30);
var keyFields = Replay.SelectKeyFields(schema, "team", saved, options);
using var keyed = new Schema(schema.Name, schema.Attributes.Select(a => a.Name != "team" ? a : a with
{
    KeyFields = keyFields.KeyFields,
}));
var layers = Replay.SelectLayers(keyed, "team", saved, options with
{
    KeyOptimism = keyFields.Chosen.Chosen?.Optimism ?? 0, // the attributes were picked on these records too
});
using var tuned = keyed.WithLayers("team", layers.Thresholds);
var tuning = Tuning.Capture(tuned, SettledCounts.Count(schema, saved, options), options).Promise("team", layers.Thresholds);
File.WriteAllText("ticket.tuning.json", tuning.ToJson());

var kept = Tuning.FromJson(File.ReadAllText("ticket.tuning.json"));
using var current = kept.Stale(schema, SettledCounts.Count(schema, saved, options), options) is null ? kept.Apply(schema) : null;
```

Settle with the answer that was in view and its promise, and `Usage.Count` over the saved records says how the answers
fared against it: [keeping the promise beside the answer](https://github.com/iyulab/gil/blob/main/docs/usage.md#keeping-the-promise-beside-the-answer).

While records keep arriving, a `Keeper` keeps that loop in one object. `Settle` puts records into the decider and into
the next choice, `Stale` says when the choice no longer stands, and `Rechoose` replays only the records settled since the
last choice — the same thresholds as `SelectLayers` on all of them, without replaying them all again:

```csharp
using var keeper = new Keeper(keyed, options);
keeper.Settle(decider, saved);
keeper.Rechoose();

// ... as records are settled ...
keeper.Settle(decider, settledNow);
if (keeper.Stale() is not null)
{
    keeper.Rechoose();
}

using var chosen = keeper.Schema; // answer with this and the decider; keeper.Tuning.PromiseOf gives the promise
```

## Choosing what to trust

A threshold trades precision for coverage: Gil holds the precision you ask for and reports the coverage it reaches. The
choice is yours to check, and these are the points to know before relying on it.
[docs/choosing.md](https://github.com/iyulab/gil/blob/main/docs/choosing.md) has each in full, with what was measured.

- **Leave an attribute unanswered when no threshold stands.** A layer without a `Chosen` threshold should not answer on
  its own; that records that what has been settled does not yet decide the attribute.
- **Do not set `MinimumAnswered` below 30.** On a handful of lucky answers an early threshold does not hold.
- **Show `Promise`, not the replay's precision.** It is lowered for how few answers it rests on and for having been
  picked on them. It is a floor for all the answers together, not a forecast for one of them.
- **Set the target from what a wrong answer costs.** If undoing one costs ρ entries, answering pays only above a
  precision of 1 − 1/ρ: 0.8 at five, 0.9 at ten.
- **Name the values that must not be missed** in `MustCatch`. A threshold cannot hold a rare value back; this does, once
  one has been settled under a key the record has.
- **Settle what the application fills as `Fill`,** and have a few, drawn at random, settled again unseen as `Check`.
  Otherwise nothing says when the fills go wrong.
- **Name the batch** (`Record.Batch`) where records arrive many at a time from one source: a replay then sees fewer
  independent cases than it counts, and its precision is optimistic.
- **Start anew when a code list changes meaning.** A memory carried across a revision answers with the old meaning, and
  choosing again does not mend it. A promise is an average: a value just come into use can be answered wrongly while it holds.
- **Choose again after an upgrade** and as records accumulate; `Stale` says when.

## Documentation

| Page | What it covers |
|---|---|
| [Using the decision core](https://github.com/iyulab/gil/blob/main/docs/usage.md) | Plugging in a judge, keeping the promise beside an answer, reading the usage counts, what a keeper replays |
| [Choosing what to trust](https://github.com/iyulab/gil/blob/main/docs/choosing.md) | Targets, promises, which settlements to count, checks, batches, revisions, key attributes, coarse classes, typing |
| [Where the numbers come from](https://github.com/iyulab/gil/blob/main/docs/measurements.md) | The public data behind each measurement, and which can be run again |
| [The settled-record line](https://github.com/iyulab/gil/blob/main/docs/settled-records.md) | The JSON line every binding reads, and what to keep before Gil is in use |
| [Text normalization](https://github.com/iyulab/gil/blob/main/docs/text-normalization.md) | How texts and keys are compared |
| [The tree judgment path](https://github.com/iyulab/gil/blob/main/docs/tree.md) | The experimental path in front of an LLM, with a walkthrough |
| [Build and test](https://github.com/iyulab/gil/blob/main/docs/building.md) | Building the native library, the goldens, the C ABI, packing |

Python and Rust have their own READMEs: [Python](https://github.com/iyulab/gil/blob/main/bindings/python/README.md), [Rust](https://github.com/iyulab/gil/blob/main/crates/gil/README.md).

## Packages

| Project | Contents |
|---|---|
| `Gil.Abstractions` | The model ports: `IChatModel` and `IEmbeddingModel` with their requests and results |
| `Gil` | The decision core, native (Rust) behind its C ABI: schemas, settled records, deciders, open records and their typed answers, threshold replay and tuning, usage counts, asking advice (`GIL0005`). It needs no other package |
| `Gil.Review` | Review statistics for checking automated decisions by hand: stratified samples, Neyman allocation, weighted estimates with intervals, agreement between reviewers — native (Rust) behind its C ABI. It needs no other package |
| `Gil.Tree` | Everything experimental (`GIL0001`–`GIL0004`): the tree judgment path — the tree YAML reader/writer, the single-token judge, the greedy traverser, output contracts, the fallback generator, slot filling, the resolver (memory → tree → narrowed fallback → full fallback), habits and their promotion, deactivation and differentiation, shadows — and what it is built on: the memories of confirmed answers, the call recorders and energy model, the telemetry contracts |
| `Gil.IronHive` | Chat and embedding models through any IronHive generator, with ready-made ones for OpenAI-compatible servers (retry rules for busy shared servers, the response kept as received). Optional: implement `IChatModel` and `IEmbeddingModel` yourself and `Gil` needs nothing else. No longer published: 0.26.0 is its last package, and the source stays here with the tree track |
| `Gil.Sqlite` | The telemetry store: every trace and model call, habit statistics, promotion and review logs in one SQLite file whose layout is the contract below. Optional: `Gil.Tree` takes any `ITelemetrySink`, and a consumer that keeps no telemetry ships no SQLite native library. No longer published: 0.26.0 is its last package, and the source stays here with the tree track |
| `Gil.Core.Tests` | Tests of the decision core through its .NET API, reproducing the Rust core's goldens |
| `Gil.Tests` | Unit tests of the experimental tracks and the compatibility fixture writer |

The `Gil` package carries the decision core's native library for eight runtimes, and the .NET host loads the one for
the platform it runs on:

| Runtime | Built for |
|---|---|
| `linux-x64`, `linux-arm64` | glibc 2.28 or later (the manylinux 2.28 baseline) |
| `linux-musl-x64`, `linux-musl-arm64` | musl 1.2 or later, such as Alpine 3.17 or later, with `libgcc` (which .NET needs there too) |
| `osx-x64`, `osx-arm64` | macOS 11 or later |
| `win-x64`, `win-arm64` | Windows, with the C runtime linked in (no Visual C++ redistributable needed) |

On any other runtime — 32-bit platforms, for one — the first call throws a
`DllNotFoundException` that names the runtime; build the library from this repository
(`cargo build --release -p gil-ffi`) and put it next to the application.

## Stability

The library has a supported surface and an experimental one.

**Supported** are the decision core (`Gil`, but for asking advice), the chat and embedding model ports
(`Gil.Abstractions`) and their IronHive models. Within 0.x a release may still change them; each such change is listed in the changelog under **Breaking** with what to do.

**Experimental** types carry `[Experimental]`. Using one is a compile error until its id is suppressed, and a marked
type may change shape or be removed in any release without a migration note.

| Id | Covers |
|---|---|
| `GIL0001` | The tree judgment path: `Resolver`, task and tree definitions, `TreeYaml`, traversal, one-token judging (`JudgeCandidate`, `Judgment`), `PromptLanguage`, output contracts and fallback generation, and `ResolverJudge`, the resolver as the decision core's external judge |
| `GIL0002` | Habit promotion: proposals and their review, deactivation, differentiation, shadow evidence |
| `GIL0003` | Recording and pricing: `ITelemetrySink` and `SqliteTelemetryStore`, the call recorders, `EnergyModel`, `EmbeddingGeneratorModel`, statistics, rebuilding a memory from the feedback log |
| `GIL0004` | The memory of confirmed answers: `IMemory`, `MemoryMatch`, `LexicalMemory`, `EmbeddingMemory`, `CircuitBreakingMemory` |
| `GIL0005` | Asking advice in the decision core: `AskPlanner`, `AskAdvice` |
| `GIL0010` | Watching the realized precision in the decision core: a `Keeper` that says, as a stale reason, when the answers stopped keeping the promise (`SelectionOptions.WatchRealized`, `Stale.Realized`), the same without a `Keeper` (`Keeper.StaleRealized`), and the last answers value by settled value (`Keeper.RealizedValues`, `RealizedValue`) |
| `GIL0014` | A threshold for a judge outside Gil, chosen from its scores and what people settled (`Replay.SelectScoreThreshold`, `Replay.ScoredDecisions`, `ScoredDecision`, `Record.Scores`) |
| `GIL0016` | Uncounted batches in the decision core: a selection or a `Keeper` that takes the records of named batches into memory without counting them (`SelectionOptions.UncountedBatches`) |
| `GIL0017` | A judge outside Gil where a value to catch holds a record back: asking it there, and its threshold under a ceiling on missed values (`AttributeDefinition.AskWhenCaught`, `Answer.Caught`, `Replay.SelectHeldThreshold`, `Replay.HeldDecisions`, `JudgedDecision`, `HeldReplay`) |

Suppress the ids of what you use, in the project file or around the code:

```xml
<PropertyGroup>
  <NoWarn>$(NoWarn);GIL0001;GIL0003</NoWarn>
</PropertyGroup>
```

[The tree judgment path](https://github.com/iyulab/gil/blob/main/docs/tree.md) describes the experimental path and walks through it: the
walkthrough needs `GIL0001`, `GIL0003` and `GIL0004`, and `GIL0002` for its habit promotion part.

## License

Apache-2.0
