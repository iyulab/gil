using System.Buffers;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Gil;

/// <summary>Choosing an attribute's thresholds by replaying settled records in settlement order, in the native core —
/// the records cross once, as their handle.</summary>
public static class Replay
{
    /// <summary>How many of the latest records replayed <see cref="ThresholdChoice.Promise"/> is taken over — every
    /// record in settlement order counts, whether or not it was asked about. The core's <c>RECENT_RECORDS</c>.</summary>
    public const int RecentRecords = 5_000;

    /// <summary>How many standard errors below the measured precision <see cref="ThresholdRule.Pooled"/> holds the target
    /// at. The core's <c>POOLED_STANDARD_ERRORS</c>.</summary>
    public const double PooledStandardErrors = 1.645;

    /// <summary>How many of the attribute's latest lookups <see cref="ThresholdRule.Pooled"/> chooses on, at the least.
    /// The core's <c>POOLED_RECENT_LOOKUPS</c>.</summary>
    public const int PooledRecentLookups = 5_000;

    /// <summary>How many answers, under the attribute's thresholds as they stand, <see cref="ThresholdRule.Pooled"/>
    /// reaches back for when its latest lookups hold fewer. The core's <c>POOLED_RECENT_ANSWERS</c>.</summary>
    public const int PooledRecentAnswers = 1_000;

    /// <summary>How many times <see cref="BatchCheck"/> splits the latest records in two. The core's
    /// <c>BATCH_SPLITS</c>.</summary>
    public const int BatchSplits = 20;

    /// <summary>The key and similar record thresholds for <paramref name="attribute"/>, with the replay's decision
    /// records when <see cref="SelectionOptions.Decisions"/> asks for them.</summary>
    /// <exception cref="ArgumentException">The options are out of range, or the attribute is not decided.</exception>
    public static LayerSelection SelectLayers(
        Schema schema, string attribute, SettledRecords records, SelectionOptions options) =>
        Read(SelectLayersJson(schema, attribute, records, options), CoreJson.Default.LayerSelection);

    /// <summary>The thresholds of <paramref name="attribute"/>'s coarse level, as <see cref="SelectLayers"/> gives
    /// them.</summary>
    /// <exception cref="ArgumentException">The options are out of range, or the attribute has no coarse level.</exception>
    public static LayerSelection SelectCoarse(
        Schema schema, string attribute, SettledRecords records, SelectionOptions options) =>
        Read(SelectCoarseJson(schema, attribute, records, options), CoreJson.Default.LayerSelection);

    /// <summary>The observed attributes the key layer of <paramref name="attribute"/> should lean on, and the trials
    /// that chose them.</summary>
    /// <exception cref="ArgumentException">The options are out of range, or the attribute is not decided.</exception>
    public static KeyFieldsChoice SelectKeyFields(
        Schema schema, string attribute, SettledRecords records, SelectionOptions options) =>
        Read(SelectKeyFieldsJson(schema, attribute, records, options), CoreJson.Default.KeyFieldsChoice);

    /// <summary>How concentrated <paramref name="attribute"/>'s values are under each observed attribute's keys — what
    /// <see cref="AttributeDefinition.KeyConcentrations"/> takes.</summary>
    /// <exception cref="ArgumentException">The attribute is not decided.</exception>
    public static IReadOnlyDictionary<string, double> SelectKeyConcentrations(
        Schema schema, string attribute, SettledRecords records) =>
        Read(SelectKeyConcentrationsJson(schema, attribute, records), CoreJson.Default.IReadOnlyDictionaryStringDouble);

    /// <summary>Experimental. The threshold of a judge outside Gil, chosen from its scores and what people settled and
    /// nothing else: the lowest score down to which every band of its answers met
    /// <see cref="SelectionOptions.TargetPrecision"/>, with the answer rate and the promise a memory layer gets. Admit the
    /// judge's answers as trusted at or above <c>Chosen.Threshold</c> and show <c>Chosen.Promise</c> beside them;
    /// <c>Chosen</c> is null when no threshold stands. Only <see cref="SelectionOptions.TargetPrecision"/> and
    /// <see cref="SelectionOptions.MinimumAnswered"/> are read. It does not choose how often to check the judge or where to
    /// send what it will not answer.</summary>
    /// <exception cref="ArgumentException">The options are out of range, or a score is not finite, or a weight is not
    /// positive.</exception>
    [Experimental(Stability.ScoreThreshold, UrlFormat = Stability.Url)]
    public static ThresholdReplay SelectScoreThreshold(
        IReadOnlyList<ScoredDecision> decisions, SelectionOptions options) =>
        Read(SelectScoreThresholdJson(decisions, options), CoreJson.Default.ThresholdReplay);

    /// <summary>The replay of <see cref="SelectScoreThreshold"/> as the core gives it.</summary>
    internal static unsafe string SelectScoreThresholdJson(
        IReadOnlyList<ScoredDecision> decisions, SelectionOptions options)
    {
        ArgumentNullException.ThrowIfNull(decisions);
        ArgumentNullException.ThrowIfNull(options);
        var list = new Utf8(JsonSerializer.Serialize(decisions, CoreJson.Default.IReadOnlyListScoredDecision));
        var json = new Utf8(Options(options));
        nuint length;
        fixed (byte* d = &list.Pin())
        fixed (byte* o = &json.Pin())
        {
            return Native.Result(Native.SelectScoreThreshold(list.At(d), json.At(o), &length));
        }
    }

    /// <summary>Experimental. The decisions a judge outside Gil made about <paramref name="attribute"/>, read from settled
    /// records — what <see cref="SelectScoreThreshold"/> takes. A record counts when the attribute was settled with the
    /// judge's answer in view (<see cref="Record.Sources"/> is <see cref="Source.External"/>), the record keeps the
    /// judge's score (<see cref="Record.Scores"/>) and the value it suggested, and a person accepted it, corrected it
    /// or, not having seen it, settled the case again (<see cref="SettlementKind.Check"/>). <c>Right</c> is whether the
    /// suggested value is the settled one; a check counts as one over the probability it was drawn with. A case the
    /// judge was asked and gave no candidate for leaves no trace in a record, so the answer rate that comes out is among
    /// the cases it answered, unless the caller adds those as decisions without a score. A record settled again under
    /// the same id appears once for each time it was written: pass the records that count.</summary>
    [Experimental(Stability.ScoreThreshold, UrlFormat = Stability.Url)]
    public static IReadOnlyList<ScoredDecision> ScoredDecisions(SettledRecords records, string attribute) =>
        Read(ScoredDecisionsJson(records, attribute), CoreJson.Default.IReadOnlyListScoredDecision);

    /// <summary>The decisions of <see cref="ScoredDecisions"/> as the core gives them.</summary>
    internal static unsafe string ScoredDecisionsJson(SettledRecords records, string attribute)
    {
        ArgumentNullException.ThrowIfNull(records);
        ArgumentNullException.ThrowIfNull(attribute);
        var name = new Utf8(attribute);
        nuint length;
        fixed (byte* a = &name.Pin())
        {
            return Native.Result(Native.ScoredDecisions(records.Handle, name.At(a), &length));
        }
    }

    /// <summary>Experimental. The threshold of a judge outside Gil on records held back because a value the attribute must
    /// not miss was settled under their keys (<see cref="Answer.Caught"/>): the lowest score at which its answers keep
    /// <see cref="SelectionOptions.TargetPrecision"/> and miss at most <paramref name="missCeiling"/> of the values in
    /// <paramref name="mustCatch"/>. A case settled with one of them and answered with a value that is none of them is a
    /// miss. Pass the decisions made on such records and no others (<see cref="HeldDecisions"/> reads them). The ceiling is
    /// yours to set: how often a person settling the same cases misses is the share to compare it with.</summary>
    /// <exception cref="ArgumentException">The options or the ceiling are out of range, no value to catch is named, or a
    /// decision has a score without a value (or a value without a score), a score that is not finite or a weight that is
    /// not positive.</exception>
    [Experimental(Stability.HeldJudge, UrlFormat = Stability.Url)]
    public static unsafe HeldReplay SelectHeldThreshold(
        IReadOnlyList<string> mustCatch, IReadOnlyList<JudgedDecision> decisions, SelectionOptions options, double missCeiling)
    {
        ArgumentNullException.ThrowIfNull(mustCatch);
        ArgumentNullException.ThrowIfNull(decisions);
        ArgumentNullException.ThrowIfNull(options);
        var values = new Utf8(JsonSerializer.Serialize(mustCatch, CoreJson.Default.IReadOnlyListString));
        var list = new Utf8(JsonSerializer.Serialize(decisions, CoreJson.Default.IReadOnlyListJudgedDecision));
        var json = new Utf8(Options(options));
        nuint length;
        fixed (byte* v = &values.Pin())
        fixed (byte* d = &list.Pin())
        fixed (byte* o = &json.Pin())
        {
            return Read(
                Native.Result(Native.SelectHeldThreshold(values.At(v), list.At(d), json.At(o), missCeiling, &length)),
                CoreJson.Default.HeldReplay);
        }
    }

    /// <summary>Experimental. The decisions a judge outside Gil made about <paramref name="attribute"/> on records held back
    /// by a value to catch, for <see cref="SelectHeldThreshold"/>: the records are replayed in settlement order, and each is
    /// kept when a value the attribute must not miss had been settled under its keys before it and the judge's answer is
    /// known from it, as <see cref="ScoredDecisions"/> reads it.</summary>
    /// <exception cref="ArgumentException">The attribute is not decided, or names no value to catch.</exception>
    [Experimental(Stability.HeldJudge, UrlFormat = Stability.Url)]
    public static unsafe IReadOnlyList<JudgedDecision> HeldDecisions(
        Schema schema, string attribute, SettledRecords records)
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(attribute);
        ArgumentNullException.ThrowIfNull(records);
        var name = new Utf8(attribute);
        nuint length;
        fixed (byte* a = &name.Pin())
        {
            return Read(
                Native.Result(Native.HeldDecisions(schema.Handle, name.At(a), records.Handle, &length)),
                CoreJson.Default.IReadOnlyListJudgedDecision);
        }
    }

    private static T Read<T>(string json, JsonTypeInfo<T> type) =>
        JsonSerializer.Deserialize(json, type)!;

    /// <summary>The key and similar record thresholds for <paramref name="attribute"/>: <c>{"thresholds": …}</c>, with
    /// <c>"decisions"</c> when asked for.</summary>
    /// <exception cref="ArgumentException">The options are out of range, or the attribute is not decided.</exception>
    internal static unsafe string SelectLayersJson(
        Schema schema, string attribute, SettledRecords records, SelectionOptions options) =>
        Select(&Native.SelectLayers, schema, attribute, records, options);

    /// <summary>The thresholds of <paramref name="attribute"/>'s coarse level, as <see cref="SelectLayersJson"/> gives
    /// them.</summary>
    /// <exception cref="ArgumentException">The options are out of range, or the attribute has no coarse level.</exception>
    internal static unsafe string SelectCoarseJson(
        Schema schema, string attribute, SettledRecords records, SelectionOptions options) =>
        Select(&Native.SelectCoarse, schema, attribute, records, options);

    /// <summary>The observed attributes the key layer of <paramref name="attribute"/> should lean on, and the trials
    /// that chose them.</summary>
    /// <exception cref="ArgumentException">The options are out of range, or the attribute is not decided.</exception>
    internal static unsafe string SelectKeyFieldsJson(
        Schema schema, string attribute, SettledRecords records, SelectionOptions options) =>
        Select(&Native.SelectKeyFields, schema, attribute, records, options);

    /// <summary>How concentrated <paramref name="attribute"/>'s values are under each observed attribute's keys.</summary>
    /// <exception cref="ArgumentException">The attribute is not decided.</exception>
    internal static unsafe string SelectKeyConcentrationsJson(Schema schema, string attribute, SettledRecords records)
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(attribute);
        ArgumentNullException.ThrowIfNull(records);
        var name = new Utf8(attribute);
        nuint length;
        fixed (byte* a = &name.Pin())
        {
            return Native.Result(Native.SelectKeyConcentrations(schema.Handle, name.At(a), records.Handle, &length));
        }
    }

    private static unsafe string Select(
        delegate*<SchemaHandle, Native.Str, RecordsHandle, Native.Str, nuint*, int> select, Schema schema, string attribute, SettledRecords records, SelectionOptions options)
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(attribute);
        ArgumentNullException.ThrowIfNull(records);
        ArgumentNullException.ThrowIfNull(options);
        var name = new Utf8(attribute);
        var json = new Utf8(Options(options));
        nuint length;
        fixed (byte* a = &name.Pin())
        fixed (byte* o = &json.Pin())
        {
            return Native.Result(select(schema.Handle, name.At(a), records.Handle, json.At(o), &length));
        }
    }

    /// <summary>The options as the C ABI reads them.</summary>
    internal static string Options(SelectionOptions options)
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            writer.WriteNumber("target_precision", options.TargetPrecision);
            writer.WriteNumber("minimum_answered", options.MinimumAnswered);
            if (options.Counting is { } counting)
            {
                writer.WriteStartArray("counting");
                foreach (var kind in counting)
                {
                    writer.WriteStringValue(kind.ToString());
                }

                writer.WriteEndArray();
            }

            if (options.UncountedBatches is { Count: > 0 } uncounted)
            {
                writer.WriteStartArray("uncounted_batches");
                foreach (var batch in uncounted)
                {
                    writer.WriteStringValue(batch);
                }

                writer.WriteEndArray();
            }

            writer.WriteString("rule", options.Rule switch
            {
                ThresholdRule.Pooled => "pooled",
                _ => "every_band",
            });
            writer.WriteBoolean("decisions", options.Decisions);
            writer.WriteNumber("key_optimism", options.KeyOptimism);
            writer.WriteNumber("typed_longest", options.TypedLongest);
            if (options.WatchRealized)
            {
                writer.WriteBoolean("watch_realized", true);
            }

            if (options.Threads is { } threads)
            {
                ArgumentOutOfRangeException.ThrowIfLessThan(threads, 1, nameof(options));
                writer.WriteNumber("threads", threads);
            }

            writer.WriteEndObject();
        }

        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }
}

/// <summary>A tuning through the C ABI, as JSON in the core's form.</summary>
internal static class TuningJson
{
    /// <summary>What a choice asked as <paramref name="options"/> counts of <paramref name="records"/>.</summary>
    internal static unsafe string CountJson(Schema schema, SettledRecords records, SelectionOptions options)
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(records);
        ArgumentNullException.ThrowIfNull(options);
        Native.EnsureCompatible();
        var json = new Utf8(Replay.Options(options));
        nuint length;
        fixed (byte* o = &json.Pin())
        {
            return Native.Result(Native.SettledCount(schema.Handle, records.Handle, json.At(o), &length));
        }
    }

    /// <summary>The counts as the core reads them.</summary>
    private static Utf8 Counts(SettledCounts settled)
    {
        ArgumentNullException.ThrowIfNull(settled);
        ArgumentOutOfRangeException.ThrowIfNegative(settled.Records, nameof(settled));
        return new Utf8(JsonSerializer.Serialize(settled, CoreJson.Default.SettledCounts));
    }

    /// <summary>The chosen settings of the schema's decided attributes, chosen on <paramref name="settled"/> as
    /// <paramref name="options"/> asked (the target, the fewest answers, the kinds counted, the batches left out and the
    /// rule; the rest are not read).</summary>
    internal static unsafe string CaptureJson(Schema schema, SettledCounts settled, SelectionOptions options)
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(options);
        var counts = Counts(settled);
        var json = new Utf8(Replay.Options(options));
        nuint length;
        fixed (byte* c = &counts.Pin())
        fixed (byte* o = &json.Pin())
        {
            return Native.Result(Native.TuningCapture(schema.Handle, counts.At(c), json.At(o), &length));
        }
    }

    /// <summary>The tuning with what <paramref name="attribute"/>'s layers selection promised — its
    /// <c>thresholds</c>, JSON as <see cref="Replay.SelectLayersJson"/> gives them — or, when <paramref name="coarse"/>,
    /// what its coarse selection promised.</summary>
    /// <exception cref="ArgumentException">The tuning or the thresholds do not read.</exception>
    internal static unsafe string PromiseJson(
        string tuningJson, string attribute, string thresholdsJson, bool coarse = false)
    {
        ArgumentNullException.ThrowIfNull(tuningJson);
        ArgumentNullException.ThrowIfNull(attribute);
        ArgumentNullException.ThrowIfNull(thresholdsJson);
        var tuning = new Utf8(tuningJson);
        var name = new Utf8(attribute);
        var thresholds = new Utf8(thresholdsJson);
        nuint length;
        fixed (byte* t = &tuning.Pin())
        fixed (byte* a = &name.Pin())
        fixed (byte* h = &thresholds.Pin())
        {
            return Native.Result(coarse
                ? Native.TuningPromiseCoarse(tuning.At(t), name.At(a), thresholds.At(h), &length)
                : Native.TuningPromise(tuning.At(t), name.At(a), thresholds.At(h), &length));
        }
    }

    /// <summary>A new schema: <paramref name="schema"/> with the tuning's settings put back on its attributes.</summary>
    /// <exception cref="ArgumentException">The tuning does not read, or the schema it makes breaks a schema rule.</exception>
    internal static unsafe Schema Apply(string tuningJson, Schema schema)
    {
        ArgumentNullException.ThrowIfNull(tuningJson);
        ArgumentNullException.ThrowIfNull(schema);
        var tuning = new Utf8(tuningJson);
        nint output;
        fixed (byte* t = &tuning.Pin())
        {
            Native.Check(Native.TuningApply(tuning.At(t), schema.Handle, &output));
        }

        return Schema.Own(output);
    }

    /// <summary>Why the tuning no longer stands for <paramref name="schema"/> with <paramref name="settled"/> now, were
    /// it chosen now as <paramref name="options"/> ask, as JSON — <c>null</c> while it does.</summary>
    /// <exception cref="ArgumentException">The tuning does not read, or the options are out of range.</exception>
    internal static unsafe string? StaleJson(string tuningJson, Schema schema, SettledCounts settled, SelectionOptions options)
    {
        ArgumentNullException.ThrowIfNull(tuningJson);
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(options);
        var counts = Counts(settled);
        var tuning = new Utf8(tuningJson);
        var asked = new Utf8(Replay.Options(options));
        nuint length;
        string found;
        fixed (byte* t = &tuning.Pin())
        fixed (byte* c = &counts.Pin())
        fixed (byte* o = &asked.Pin())
        {
            found = Native.Result(Native.TuningStale(tuning.At(t), schema.Handle, counts.At(c), asked.At(o), &length));
        }

        return found == "null" ? null : found;
    }

    /// <summary>Why a tuning carried from elsewhere no longer stands for <paramref name="schema"/>, as JSON — <c>null</c>
    /// while it does.</summary>
    /// <exception cref="ArgumentException">The tuning does not read.</exception>
    internal static unsafe string? StaleCarriedJson(string tuningJson, Schema schema)
    {
        ArgumentNullException.ThrowIfNull(tuningJson);
        ArgumentNullException.ThrowIfNull(schema);
        var tuning = new Utf8(tuningJson);
        nuint length;
        string found;
        fixed (byte* t = &tuning.Pin())
        {
            found = Native.Result(Native.TuningStaleCarried(tuning.At(t), schema.Handle, &length));
        }

        return found == "null" ? null : found;
    }
}

/// <summary>Counts of how a decided attribute's answers fared — content-free, for a host to report.</summary>
public static class Usage
{
    /// <summary>The counts over the decisions <paramref name="records"/> settled, per attribute. A record keeps what was
    /// in view when it was settled (<see cref="Record.Suggested"/>, <see cref="Record.Sources"/>,
    /// <see cref="Record.Promises"/>) beside how each attribute was settled: an attribute counts as answered when its
    /// record names the layer the answer came from, or was accepted or corrected, and as turned down when the answer was
    /// in view and nothing was settled. A check was right when the answer kept from view was settled or, where the answer
    /// was a coarse level's class, a value of that class — <paramref name="schema"/>, the one the records were settled
    /// on, says which class a value is of. An attribute it does not have is counted as one with no coarse level.</summary>
    public static IReadOnlyDictionary<string, AttributeUsage> Count(Schema schema, SettledRecords records) =>
        JsonSerializer.Deserialize(CountJson(schema, records), CoreJson.Default.IReadOnlyDictionaryStringAttributeUsage)!;

    /// <summary><see cref="Count"/> as JSON in the core's form.</summary>
    internal static unsafe string CountJson(Schema schema, SettledRecords records)
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(records);
        Native.EnsureCompatible();
        nuint length;
        return Native.Result(Native.Usage(schema.Handle, records.Handle, &length));
    }
}
