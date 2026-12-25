using System.Text.Json.Serialization;

namespace Gil;

/// <summary>What a layers or coarse selection chose: the two layers' replays and, when asked for, the replay's decision
/// records.</summary>
/// <param name="Thresholds">The replays of the two memory layers.</param>
/// <param name="Decisions">The replay's decision records, when they were asked for.</param>
public sealed record LayerSelection(LayerThresholds Thresholds, IReadOnlyList<DecisionRecord>? Decisions);

/// <summary>The replays of an attribute's two memory layers, in the order an answer consults them.</summary>
/// <param name="Key">For the key threshold, replayed on every lookup.</param>
/// <param name="Memory">For the memory threshold, replayed on the lookups the chosen key threshold would not have
/// answered.</param>
/// <param name="Batches">How much the batches the latest records were settled in flatter the promise; null when none of
/// them names its <see cref="Record.Batch"/>.</param>
public sealed record LayerThresholds(ThresholdReplay Key, ThresholdReplay Memory, BatchCheck? Batches = null);

/// <summary>What the batches among the latest <see cref="Replay.RecentRecords"/> records do to a promise. Records
/// settled together — several at once from one source, alike in what they show — can be right or wrong together, and
/// the replay then counts more independent answers than there are. The latest records are split in two
/// <see cref="Replay.BatchSplits"/> times; on each split the thresholds are chosen on one half, by the same rule, and the
/// answers they give on the other half are counted, both ways. Split by batch, no batch is on both sides; split by
/// record, batch mates are. Where <see cref="AcrossRecords"/> is above <see cref="AcrossBatches"/> by more than chance,
/// the batches flatter a promise taken on records they span, and <see cref="AcrossBatches"/> is the closer count of what
/// the next batches will get. Both count the choosing, not the thresholds chosen on all the records: on records whose
/// batches are not right or wrong together, they can sit above what the next records get by more than the promise
/// does. A record that names no batch is a batch of its own. The check moves no threshold.</summary>
/// <param name="AcrossBatches">The share of the answers counted across halves of the batches that matched, weighted;
/// null when no half chose thresholds that answered.</param>
/// <param name="AcrossBatchesAnswered">How many answers <paramref name="AcrossBatches"/> counts, over every split and
/// both ways.</param>
/// <param name="AcrossRecords">The share of the answers counted across halves of the records that matched,
/// weighted.</param>
/// <param name="AcrossRecordsAnswered">How many answers <paramref name="AcrossRecords"/> counts.</param>
/// <param name="Batches">How many batches the latest records came in, a record that names none counting as one.</param>
/// <param name="BatchSize">How many answers a batch holding more than one holds, in the mean that weighs batch sizes as
/// the correlation does (n₀); null when fewer than two batches hold more than one answer.</param>
/// <param name="Correlation">How much the answers of one batch are right or wrong together under the thresholds chosen on
/// all the records — the intraclass correlation ICC(1) of whether an answer matched.</param>
/// <param name="DesignEffect"><c>1 + (BatchSize − 1) × Correlation</c> — how many answers count as one independent
/// answer. Near one, batches flatter nothing; well above it (seven on public device event reports that flattered a
/// promise by 1.6 points), they do.</param>
public sealed record BatchCheck(
    double? AcrossBatches,
    int AcrossBatchesAnswered,
    double? AcrossRecords,
    int AcrossRecordsAnswered,
    int Batches,
    double? BatchSize,
    double? Correlation,
    double? DesignEffect);

/// <summary>What replaying settled records found for one memory layer of an attribute.</summary>
/// <param name="Chosen">The lowest threshold down to which every band of answers met the target precision; null when none
/// does.</param>
/// <param name="MostPrecise">The highest threshold that gathers at least the minimum number of answers; null when no
/// score does.</param>
/// <param name="Lookups">How many lookups the replay made.</param>
/// <param name="Candidates">How many of them found a candidate at any score.</param>
/// <param name="Keys">For the key layer of an attribute that takes one value, the state under each key that backed a best
/// value, most lookups first, then by key in scalar order.</param>
/// <param name="Absence">Why <paramref name="Chosen"/> is null; null when a threshold was chosen. A replay saved before
/// this member existed reads as null whatever it chose.</param>
/// <param name="Reach">How far the answers came toward the fewest answers a threshold may rest on, taken at the lowest
/// score and reported whether or not any threshold reaches it; null when no lookup found a candidate, and for a replay
/// saved before this member existed.</param>
public sealed record ThresholdReplay(
    ThresholdChoice? Chosen,
    ThresholdChoice? MostPrecise,
    int Lookups,
    int Candidates,
    IReadOnlyList<KeyState>? Keys,
    Absence? Absence = null,
    Reach? Reach = null);

/// <summary>What every answer a replay found is worth, taken together — the amount the fewest answers a threshold may
/// rest on is judged against. Of the answers' raw count only <see cref="ThresholdReplay.Candidates"/> says; a raw count
/// is not this, because a case drawn for a check counts as many decisions as its draw probability is small.</summary>
/// <param name="AnsweredWeight">How many decisions the answers count as together.</param>
/// <param name="EffectiveAnswered">How many independent answers they are worth, <c>AnsweredWeight² ÷ Σ weight²</c>: the
/// answer count when every answer weighs the same, fewer when a few weigh far more. The unit the minimum is judged
/// in.</param>
public sealed record Reach(double AnsweredWeight, double EffectiveAnswered);

/// <summary>Why a replay chose no threshold. A layer with no threshold gives no answer, so this is also why it abstains
/// whatever it is asked: the first cause that holds, in the order of the members.</summary>
[JsonConverter(typeof(JsonStringEnumConverter<Absence>))]
public enum Absence
{
    /// <summary>No lookup reached the layer: no settled record was counted, the memory held nothing when each was
    /// settled, or — for the memory layer — the key layer's threshold answered every lookup.</summary>
    NothingToReplay,

    /// <summary>Lookups were made, but none found a candidate at any score.</summary>
    NoCandidate,

    /// <summary>Candidates were found, but even taken at the lowest score their answers are worth fewer than the fewest
    /// answers a threshold may rest on.</summary>
    TooFewAnswers,

    /// <summary>Answers enough to rest a threshold on were found, but none was chosen: down to the highest score that
    /// gathers them, some band of answers fell short of the target precision — or, under a rule other than
    /// <see cref="ThresholdRule.EveryBand"/>, the rule took none.</summary>
    TargetNotMet,
}

/// <summary>A threshold chosen for one memory layer of an attribute, and how it did on the replay it was chosen on. A
/// checked value counts as one ÷ its draw probability lookups, so <see cref="Precision"/> and <see cref="AnswerRate"/>
/// are weighted, while <see cref="Answered"/> and <see cref="Lookups"/> count the lookups made.</summary>
/// <param name="Threshold">The lowest score down to which every band of answers met the target precision.</param>
/// <param name="Precision">The share of answers at or above the threshold that matched the settled value.</param>
/// <param name="AnswerRate">The share of lookups answered at or above the threshold.</param>
/// <param name="Answered">How many lookups were answered.</param>
/// <param name="Lookups">How many lookups the replay made.</param>
/// <param name="AnsweredWeight">The answers with their weights.</param>
/// <param name="EffectiveAnswered">How many independent answers the weighted precision is worth.</param>
/// <param name="SimilarityFloor">For the similar record layer only; always null for the key layer.</param>
/// <param name="Promise">The precision to expect of the next answers: that of the latest records' answers at or above the
/// threshold, lowered to the bottom of its Wilson score interval at one standard error.</param>
/// <param name="PromiseAnswered">How many independent answers <see cref="Promise"/> is worth.</param>
/// <param name="Optimism">How much <see cref="Promise"/> was lowered because a threshold picked for doing well on some
/// answers does less well on the next: what promises made the same way earlier in the history turned out too high by; 0 when
/// they did not.</param>
public sealed record ThresholdChoice(
    double Threshold,
    double Precision,
    double AnswerRate,
    int Answered,
    int Lookups,
    double AnsweredWeight,
    double EffectiveAnswered,
    double? SimilarityFloor,
    double Promise,
    double PromiseAnswered,
    double Optimism = 0.0);

/// <summary>Experimental. One decision a judge outside Gil — a model, a rule, a person's score — made about a case a
/// person later settled: how sure it was of its best value and whether that value was the settled one.</summary>
/// <param name="Id">Names the case; decisions settled at the same instant are taken in the scalar order of their ids.</param>
/// <param name="SettledAt">When the case was settled; decisions are replayed in this order.</param>
/// <param name="Score">How sure the judge was of its best value, on its own scale, higher meaning surer; null when it gave
/// no candidate — it still counts as a decision asked.</param>
/// <param name="Right">Whether the judge's best value was the settled one; not read when <paramref name="Score"/> is
/// null.</param>
/// <param name="Weight">How many decisions this one counts as: 1, or one ÷ its draw probability for a case drawn for a
/// check the judge did not see settled.</param>
[Experimental(Stability.ScoreThreshold, UrlFormat = Stability.Url)]
public sealed record ScoredDecision(string Id, DateTimeOffset SettledAt, double? Score, bool Right = false, double Weight = 1.0);

/// <summary>Experimental. One decision a judge outside Gil made about a case a person later settled, with the values
/// themselves, so that <see cref="Replay.SelectHeldThreshold"/> can tell an answer that missed a value to catch from one
/// that was wrong otherwise.</summary>
/// <param name="Id">Names the case; decisions settled at the same instant are taken in the scalar order of their ids.</param>
/// <param name="SettledAt">When the case was settled; decisions are replayed in this order.</param>
/// <param name="Score">How sure the judge was of its value, on its own scale, higher meaning surer; null when it gave
/// none.</param>
/// <param name="Value">The judge's best value; null exactly when <paramref name="Score"/> is.</param>
/// <param name="Settled">The value the case was settled with.</param>
/// <param name="Weight">How many decisions this one counts as, as <see cref="ScoredDecision.Weight"/>.</param>
[Experimental(Stability.HeldJudge, UrlFormat = Stability.Url)]
public sealed record JudgedDecision(
    string Id, DateTimeOffset SettledAt, double? Score, string? Value, string Settled, double Weight = 1.0);

/// <summary>Experimental. The threshold <see cref="Replay.SelectHeldThreshold"/> chose, and what each of its two conditions
/// said alone.</summary>
/// <param name="Chosen">The threshold that keeps both, with its precision, answer rate and promise; null when either does
/// not stand, or too few answers are left at it.</param>
/// <param name="Missed">Of the cases settled with a value to catch, answered or not, the share the answers at
/// <paramref name="Chosen"/> gave another value.</param>
/// <param name="MissPromise">The share of missed values to promise beside <paramref name="Chosen"/>: the upper end of the
/// interval around <paramref name="Missed"/>, at most the ceiling.</param>
/// <param name="EffectiveToCatch">How many independent cases were settled with a value to catch. With none missed, a
/// ceiling of 0.05 still takes 52 of them.</param>
/// <param name="MissThreshold">The lowest score down to which the share missed is held under the ceiling; null when no
/// score does.</param>
/// <param name="Precision">The choice for precision alone, as <see cref="Replay.SelectScoreThreshold"/> gives it.</param>
[Experimental(Stability.HeldJudge, UrlFormat = Stability.Url)]
public sealed record HeldReplay(
    ThresholdChoice? Chosen,
    double? Missed,
    double? MissPromise,
    double EffectiveToCatch,
    double? MissThreshold,
    ThresholdReplay Precision);

/// <summary>How the key layer did under one key: the lookups whose best value this key backed most strongly, and how the
/// chosen threshold treated them.</summary>
/// <param name="Key">The key, as an answer's evidence names it — <c>attribute: value</c>.</param>
/// <param name="Lookups">How many lookups this key backed the best value of.</param>
/// <param name="Answered">How many of them the chosen threshold answered; 0 when none was chosen.</param>
/// <param name="Precision">The share of those answers that matched, weighted; null when none was answered.</param>
/// <param name="Answering">Whether the chosen threshold answered this key's latest lookup.</param>
/// <param name="AnsweredWeight">The answers with their weights.</param>
/// <param name="EffectiveAnswered">How many independent answers <see cref="Precision"/> is worth.</param>
public sealed record KeyState(
    string Key,
    int Lookups,
    int Answered,
    double? Precision,
    bool Answering,
    double AnsweredWeight,
    double EffectiveAnswered);

/// <summary>The replays a single-valued attribute's typed key thresholds are chosen on, one per length typed, shortest
/// first.</summary>
/// <param name="ByLength">The replay for one, two, … characters typed.</param>
public sealed record TypedKeyThresholds(IReadOnlyList<ThresholdReplay> ByLength)
{
    /// <summary>The thresholds to set as the attribute's <see cref="AttributeDefinition.TypedKeyThresholds"/>: each replay's chosen
    /// one, null where none was.</summary>
    [JsonIgnore]
    public IReadOnlyList<double?> Thresholds => [.. ByLength.Select(r => r.Chosen?.Threshold)];
}

/// <summary>The attributes that should key a decided attribute in the key memory, chosen by replaying its key layer, and
/// the replays the choice was made from.</summary>
/// <param name="KeyFields">The attributes to name, in the order they were added; null when no narrower set gained more
/// than every attribute the attribute rests on — leave its key attributes unset.</param>
/// <param name="Chosen">The key layer's replay with the choice.</param>
/// <param name="AllFields">The key layer's replay keyed by every attribute the attribute rests on.</param>
/// <param name="Trials">Every set tried: each attribute it rests on alone, in the schema's order, then each set the greedy
/// additions tried.</param>
/// <param name="Typed">When typing was counted, the typed thresholds that go with the choice.</param>
/// <param name="Catching">What the choice does to the values not to miss; null when the attribute names none
/// (<see cref="AttributeDefinition.MustCatch"/>). A set that misses more of them in the replay than every such attribute
/// together is never the choice.</param>
public sealed record KeyFieldsChoice(
    IReadOnlyList<string>? KeyFields,
    ThresholdReplay Chosen,
    ThresholdReplay AllFields,
    IReadOnlyList<KeyFieldsTrial> Trials,
    TypedKeyThresholds? Typed,
    Catching? Catching = null);

/// <summary>One set of attributes tried for a decided attribute's key attributes, and how its key layer replayed.</summary>
/// <param name="KeyFields">The attributes that keyed the decided attribute in this replay; empty for every attribute it
/// rests on.</param>
/// <param name="Replay">The key layer's replay with them.</param>
/// <param name="Typed">When typing was counted, the typed thresholds with these attributes and their key threshold.</param>
/// <param name="Catching">What these attributes do to the values not to miss; null when the attribute names none.</param>
public sealed record KeyFieldsTrial(
    IReadOnlyList<string> KeyFields,
    ThresholdReplay Replay,
    TypedKeyThresholds? Typed,
    Catching? Catching = null);

/// <summary>What a set of key attributes does to the values an attribute must not miss
/// (<see cref="AttributeDefinition.MustCatch"/>), counted in decisions at the set's own chosen threshold, before anything is
/// typed. Such a value holds back every later record under a key it was settled under, so with fewer key attributes fewer
/// records are held back.</summary>
/// <param name="Missed">The answers given where one of those values was settled and the answer is none of them.</param>
/// <param name="MissedByAllFields">The same with every attribute the attribute rests on as its keys.</param>
/// <param name="Released">The answers given to records that would have been held back with every such attribute as a
/// key.</param>
public sealed record Catching(double Missed, double MissedByAllFields, double Released);
