using System.Diagnostics.CodeAnalysis;
using System.Text.Json.Serialization;

namespace Gil;

/// <summary>Which layer offered a candidate.</summary>
[JsonConverter(typeof(JsonStringEnumConverter<Source>))]
public enum Source : byte
{
    /// <summary>No layer.</summary>
    None = 0,

    /// <summary>The settled key memory.</summary>
    KeyMemory = 1,

    /// <summary>A similar settled record.</summary>
    SimilarRecord = 2,

    /// <summary>A judgement the host made outside the core and offered back.</summary>
    [JsonStringEnumMemberName("Model")]
    External = 3,
}

/// <summary>How a decided attribute was settled; the names are the core's.</summary>
[JsonConverter(typeof(JsonStringEnumConverter<SettlementKind>))]
public enum SettlementKind
{
    /// <summary>The answered value, kept by a person.</summary>
    Accept,

    /// <summary>A value other than the answered one.</summary>
    Correct,

    /// <summary>The answer turned down, no value settled.</summary>
    Reject,

    /// <summary>The attribute's earlier settlement undone.</summary>
    Revert,

    /// <summary>A saved value put back when a record is reopened.</summary>
    Restore,

    /// <summary>The values of an attribute that takes several.</summary>
    Set,

    /// <summary>A value a person settled with no answer in view.</summary>
    Enter,

    /// <summary>The answered value, settled by the host with no person confirming it.</summary>
    Fill,

    /// <summary>A value settled again by someone who did not see the answer, drawn with a probability.</summary>
    Check,

    /// <summary>A value suggested by something other than this decider, kept by a person.</summary>
    AcceptOther,

    /// <summary>A value a person settled in place of one suggested by something other than this decider.</summary>
    CorrectOther,

    /// <summary>A value settled by someone who did not see the answer, on a decision the host picked by a rule — because
    /// it looked doubtful, say — rather than drew at random. Memory learns it; choosing thresholds and the realized
    /// precision never count it, whatever <see cref="SelectionOptions.Counting"/> says. <see cref="AttributeUsage.Picked"/>
    /// reports such decisions apart.</summary>
    Picked,
}

/// <summary>A value offered for an attribute: its score on its layer's scale, the layer, whether the layer trusts it, and
/// what backs it.</summary>
public readonly record struct Candidate(string Value, double Score, Source Source, bool Trusted)
{
    /// <summary>What backs the candidate — none for the attribute's overall frequency and an external judgement, and
    /// none in a <see cref="PartialAnswer"/>, which leaves it out.</summary>
    public Evidence? Evidence { get; init; }
}

/// <summary>The answer for one attribute while a person types into it: the layer of the first candidate, how it is
/// offered, whether it is answered (its first candidate trusted), whether it wants an external judgement, the candidates
/// (ordered by layer priority, not by score), and the coarse class offered instead when there is one — read without JSON, so it leaves out what backs each
/// candidate, which <see cref="Answer"/> has.</summary>
public sealed record PartialAnswer(
    Source Source,
    AttributePolicy Policy,
    bool Answered,
    bool NeedsExternal,
    IReadOnlyList<Candidate> Candidates,
    Candidate? Coarse)
{
    /// <summary>Experimental (<c>GIL0017</c>). As <see cref="Answer.Caught"/>.</summary>
    [Experimental(Stability.HeldJudge, UrlFormat = Stability.Url)]
    public bool Caught { get; init; }
}

/// <summary>A value an external judgement ranked: its probability on the judgement's own scale and whether it trusts
/// it.</summary>
public readonly record struct ExternalCandidate(string Value, double Probability, bool Trusted);

/// <summary>How a layers selection chooses an attribute's two thresholds.</summary>
public enum ThresholdRule
{
    /// <summary>Each layer on its own: the lowest threshold down to which every band of its answers meets the target.
    /// </summary>
    EveryBand,

    /// <summary>The two thresholds together, as the pair that answers the most while the precision of all those answers
    /// taken together stays at or above the target at the low end of its interval.</summary>
    Pooled,

}

/// <summary>What a threshold is chosen for: the precision to keep (in (0, 1]), the fewest answers a threshold needs,
/// the settlement kinds whose lookups count (all when null), the layers' rule, whether to keep the replay's decision
/// records (the layers' and the coarse level's selections), and how many typed characters to count (the key attributes'
/// selection).</summary>
public sealed record SelectionOptions(double TargetPrecision, int MinimumAnswered)
{
    /// <summary>The settlement kinds whose lookups count; all when null.</summary>
    public IReadOnlyList<SettlementKind>? Counting { get; init; }

    /// <summary>The batches (<see cref="Record.Batch"/>) whose records are replayed into memory like any other settlement but
    /// not counted — not asked about, so no threshold or promise rests on them. For history loaded in bulk from another
    /// system, whose records carry no settlement order worth asking about: the memory learns from it and the thresholds
    /// are chosen on the records settled since. It is where a record came from, not how it was settled, so
    /// <see cref="Counting"/> is untouched, and records of other batches settled the same way still count (settling the
    /// import as a kind <see cref="Counting"/> leaves out did both at once). Null or empty counts every batch. A keeper
    /// does not go back over records it has replayed, so set it before the first record goes in.</summary>
    [Experimental(Stability.UncountedBatches, UrlFormat = Stability.Url)]
    public IReadOnlyList<string>? UncountedBatches { get; init; }

    /// <summary>How the layers' selection chooses its two thresholds.</summary>
    public ThresholdRule Rule { get; init; }

    /// <summary>Whether the layers' and the coarse level's selections keep the replay's decision records.</summary>
    public bool Decisions { get; init; }

    /// <summary>The key attributes' selection: count typing up to that many characters (0: none).</summary>
    public int TypedLongest { get; init; }

    /// <summary>The layers' selection only: the <see cref="ThresholdChoice.Optimism"/> of what
    /// <see cref="Replay.SelectKeyFields"/> chose, when it picked the attribute's key attributes on these records — the key
    /// layer's promise is lowered by it when it is more than its own. 0 for attributes chosen by hand.</summary>
    public double KeyOptimism { get; init; }

    /// <summary>The most threads one similar-record lookup of the replay is split among; null for as many as the machine
    /// offers, up to eight; 1 keeps the replay on the caller's thread. The choice is the same whatever it is.</summary>
    public int? Threads { get; init; }

    /// <summary>The keeper's only: whether <see cref="Keeper.Stale"/> also says when the answers stopped keeping the
    /// promise (<see cref="Gil.Stale.Realized"/>) — of an attribute's last 100 answers whose rightness came back
    /// (accepted, corrected, or checked against the answer in view), fewer right than the target less 0.15. It needs the
    /// settlement kinds; records settled with none, or filled by the host, leave it silent. Choosing again does not mend
    /// a revision of the code lists; a keeper started on the new edition's records does.</summary>
    [Experimental(Stability.WatchRealized, UrlFormat = Stability.Url)]
    public bool WatchRealized { get; init; }
}

