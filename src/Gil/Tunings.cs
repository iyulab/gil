using System.Collections.ObjectModel;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Gil;

/// <summary>What a choice rests on, in numbers: how many records it counts and how many settlements of each attribute —
/// what <see cref="Tuning.Capture"/> records and <see cref="Tuning.Stale"/> compares. <see cref="Count"/> counts them as
/// the replays do; a number of records alone converts to one that knows no attribute.</summary>
/// <param name="Records">The records counted: those settled, less the ones of a batch left uncounted
/// (<see cref="SelectionOptions.UncountedBatches"/>).</param>
public sealed record SettledCounts(int Records)
{
    /// <summary>By attribute, the settlements counted. An attribute not named is not known, which is not the same as 0: it
    /// is not judged.</summary>
    public IReadOnlyDictionary<string, int> Attributes { get; init; } = ReadOnlyDictionary<string, int>.Empty;

    /// <summary>What a choice asked as <paramref name="options"/> counts of <paramref name="records"/>: the records outside
    /// the batches left out and, of each decided attribute that takes one value, the settlements of a kind that counts. A
    /// record settled again counts again.</summary>
    /// <exception cref="ArgumentException">The options are out of range.</exception>
    public static SettledCounts Count(Schema schema, SettledRecords records, SelectionOptions options) =>
        JsonSerializer.Deserialize(TuningJson.CountJson(schema, records, options), CoreJson.Default.SettledCounts)!;

    /// <summary>A number of records alone, its attributes not known.</summary>
    public static implicit operator SettledCounts(int records) => new(records);
}

/// <summary>The settings the replays chose for a schema's decided attributes and what they were chosen on — one record a
/// host keeps between runs (<see cref="ToJson"/>, <see cref="FromJson"/>), puts back at start-up (<see cref="Apply"/>)
/// and asks whether it still stands (<see cref="Stale"/>).</summary>
/// <param name="Version">The core's version that chose them.</param>
/// <param name="SchemaFingerprint">The fingerprint of the settings the choice rests on. In the tuning's JSON it is 16
/// hexadecimal digits, a text — keep it whole and compare it; do not read it as a number.</param>
/// <param name="Settled">How many records were settled when they were chosen.</param>
/// <param name="TargetPrecision">The precision the replays were asked to meet.</param>
/// <param name="Attributes">Each decided attribute's chosen settings.</param>
public sealed record Tuning(
    string Version,
    [property: JsonPropertyName("schema"), JsonConverter(typeof(FingerprintConverter))] ulong SchemaFingerprint,
    int Settled,
    double TargetPrecision,
    IReadOnlyList<AttributeTuning> Attributes)
{
    /// <summary>The score scale the settings were chosen on; 0 for a tuning written before the scale was recorded.</summary>
    [JsonPropertyName("scale")]
    public uint Scale { get; init; }

    /// <summary>The fingerprint of what the choice was asked with: the target, the fewest answers, the kinds counted, the
    /// batches left out and the rule; 0 for a tuning written before it was recorded. <see cref="Stale(Schema, SettledCounts,
    /// SelectionOptions)"/> compares it.</summary>
    [JsonPropertyName("choice"), JsonConverter(typeof(FingerprintConverter))]
    public ulong Choice { get; init; }

    /// <summary>The chosen settings as <paramref name="schema"/>'s decided attributes now hold them, chosen on
    /// <paramref name="settled"/> (<see cref="SettledCounts.Count"/>, or a number of records alone) as
    /// <paramref name="options"/> asked — the target, the fewest answers, the kinds
    /// counted, the batches left out and the rule, as the selections that chose them were given them; the promises are
    /// left unrecorded — <see cref="Promise"/> records a layers selection's.</summary>
    /// <exception cref="ArgumentException">The options are out of range.</exception>
    public static Tuning Capture(Schema schema, SettledCounts settled, SelectionOptions options) =>
        Read(TuningJson.CaptureJson(schema, settled, options));

    /// <summary>A tuning kept as JSON in the core's form.</summary>
    /// <exception cref="ArgumentException">The JSON does not read as a tuning.</exception>
    public static Tuning FromJson(string json)
    {
        ArgumentNullException.ThrowIfNull(json);
        try
        {
            return Read(json);
        }
        catch (JsonException e)
        {
            throw new ArgumentException($"a tuning does not read: {e.Message}", nameof(json), e);
        }
    }

    /// <summary>The tuning as JSON in the core's form, to keep.</summary>
    public string ToJson() => JsonSerializer.Serialize(this, CoreJson.Default.Tuning);

    /// <summary>The tuning with what <paramref name="attribute"/>'s layers selection promised: the precisions its chosen
    /// key and memory thresholds promised for the next answers.</summary>
    /// <exception cref="ArgumentException">The tuning has no such attribute.</exception>
    public Tuning Promise(string attribute, LayerThresholds thresholds)
    {
        ArgumentNullException.ThrowIfNull(thresholds);
        return Read(TuningJson.PromiseJson(
            ToJson(), attribute, JsonSerializer.Serialize(thresholds, CoreJson.Default.LayerThresholds)));
    }

    /// <summary>What the layer an answer came from promised for <paramref name="attribute"/>: the key layer's promise for
    /// an answer from <see cref="Source.KeyMemory"/>, the similar record layer's for one from
    /// <see cref="Source.SimilarRecord"/>; null for no answer, an outside judgement, an attribute the tuning does not
    /// name, or a promise it did not record (<see cref="Promise"/>). It reads the value's layers only: a coarse class
    /// offered instead (the answer's <c>Coarse</c>) names the layer that backs the class, and what the value's layer
    /// promised is not what the class's does — its promise is <see cref="CoarsePromiseOf"/>'s.</summary>
    public double? PromiseOf(string attribute, Source source)
    {
        ArgumentNullException.ThrowIfNull(attribute);
        var tuned = Attributes.FirstOrDefault(a => a.Attribute == attribute);
        return source switch
        {
            Source.KeyMemory => tuned?.KeyPromise,
            Source.SimilarRecord => tuned?.MemoryPromise,
            _ => null,
        };
    }

    /// <summary>The tuning with what <paramref name="attribute"/>'s coarse selection
    /// (<see cref="Replay.SelectCoarse"/>) promised: the precisions its coarse level's chosen thresholds promised for the
    /// next classes it offers.</summary>
    /// <exception cref="ArgumentException">The tuning has no such attribute.</exception>
    public Tuning PromiseCoarse(string attribute, LayerThresholds thresholds)
    {
        ArgumentNullException.ThrowIfNull(thresholds);
        return Read(TuningJson.PromiseJson(
            ToJson(), attribute, JsonSerializer.Serialize(thresholds, CoreJson.Default.LayerThresholds), coarse: true));
    }

    /// <summary>What the coarse level promised for a class it offered for <paramref name="attribute"/>, by the layer that
    /// backs the class (the coarse candidate's source): the level's key promise for <see cref="Source.KeyMemory"/>, its
    /// memory promise for <see cref="Source.SimilarRecord"/>; null as for <see cref="PromiseOf"/>
    /// (<see cref="PromiseCoarse"/> records them). A class offered as a guess — not trusted — was not promised
    /// anything.</summary>
    public double? CoarsePromiseOf(string attribute, Source source)
    {
        ArgumentNullException.ThrowIfNull(attribute);
        var tuned = Attributes.FirstOrDefault(a => a.Attribute == attribute);
        return source switch
        {
            Source.KeyMemory => tuned?.CoarseKeyPromise,
            Source.SimilarRecord => tuned?.CoarseMemoryPromise,
            _ => null,
        };
    }

    /// <summary>A new schema: <paramref name="schema"/> with these settings put back on its attributes.</summary>
    /// <exception cref="ArgumentException">The schema they make breaks a schema rule — settings chosen for another schema
    /// may name key attributes this one does not have.</exception>
    public Schema Apply(Schema schema) => TuningJson.Apply(ToJson(), schema);

    /// <summary>Why the tuning no longer stands for <paramref name="schema"/> with <paramref name="settled"/> now, were
    /// it chosen now as <paramref name="options"/> ask — another version of the core, a changed setting it rests on, what
    /// it was asked with changed (<see cref="Stale.Choice"/>), a tenth more or fewer records, or a tenth more or fewer
    /// counted settlements of one attribute (<see cref="Stale.AttributeSettled"/>, judged where both the tuning and
    /// <paramref name="settled"/> know them) — or null while it does.</summary>
    /// <exception cref="ArgumentException">The options are out of range.</exception>
    public Stale? Stale(Schema schema, SettledCounts settled, SelectionOptions options) =>
        TuningJson.StaleJson(ToJson(), schema, settled, options) is { } found
            ? JsonSerializer.Deserialize(found, CoreJson.Default.Stale)
            : null;

    /// <summary>Why a tuning <b>carried from elsewhere</b> — thresholds chosen on records kept in another store, which
    /// cannot be chosen again here — no longer stands for <paramref name="schema"/>: another score scale
    /// (<see cref="Stale.Scale"/>) or a changed setting the choice rests on (<see cref="Stale.Schema"/>); null while it
    /// does. Another version of the core, what it was asked with, or a different number of settled records here, is no
    /// reason — <see cref="Stale(Schema, SettledCounts, SelectionOptions)"/> says those for a tuning chosen on this store's own
    /// records.</summary>
    public Stale? StaleCarried(Schema schema) =>
        TuningJson.StaleCarriedJson(ToJson(), schema) is { } found
            ? JsonSerializer.Deserialize(found, CoreJson.Default.Stale)
            : null;

    private static Tuning Read(string json) => JsonSerializer.Deserialize(json, CoreJson.Default.Tuning)!;
}

/// <summary>One decided attribute's chosen settings, with the promises the replays made for them.</summary>
/// <param name="Attribute">The decided attribute.</param>
public sealed record AttributeTuning(string Attribute)
{
    /// <summary>Its key attributes.</summary>
    public IReadOnlyList<string>? KeyFields { get; init; }

    /// <summary>How readily each key attribute's keys are believed.</summary>
    public IReadOnlyDictionary<string, double> KeyConcentrations { get; init; } = ReadOnlyDictionary<string, double>.Empty;

    /// <summary>The key layer's threshold.</summary>
    public double? KeyThreshold { get; init; }

    /// <summary>The key layer's thresholds for one, two, … characters typed.</summary>
    public IReadOnlyList<double?>? TypedKeyThresholds { get; init; }

    /// <summary>The similar record layer's threshold.</summary>
    public double? MemoryThreshold { get; init; }

    /// <summary>The similar record layer's similarity floor.</summary>
    public double? MemoryFloor { get; init; }

    /// <summary>The coarse level's key threshold.</summary>
    public double? CoarseKeyThreshold { get; init; }

    /// <summary>The coarse level's memory threshold.</summary>
    public double? CoarseMemoryThreshold { get; init; }

    /// <summary>The coarse level's similarity floor.</summary>
    public double? CoarseMemoryFloor { get; init; }

    /// <summary>The precision the key layer's chosen threshold promised for the next answers; null when none was
    /// recorded.</summary>
    public double? KeyPromise { get; init; }

    /// <summary>The precision the similar record layer's chosen threshold promised for the next answers.</summary>
    public double? MemoryPromise { get; init; }

    /// <summary>The precision the coarse level's chosen key threshold promised for the next classes it offers.</summary>
    public double? CoarseKeyPromise { get; init; }

    /// <summary>The precision the coarse level's chosen memory threshold promised for the next classes it
    /// offers.</summary>
    public double? CoarseMemoryPromise { get; init; }

    /// <summary>How many of this attribute's settlements the choice counted (<see cref="SettledCounts.Attributes"/>); null
    /// when it was not told, as in a tuning written before it was recorded — then the attribute's own count is no reason
    /// to choose again.</summary>
    public int? Settled { get; init; }
}

/// <summary>Experimental (<c>GIL0010</c>). How the last answers to the records settled as one value came back
/// (<see cref="Keeper.RealizedValues"/>).</summary>
/// <param name="Value">The settled value.</param>
/// <param name="Right">How many of the last <paramref name="Judged"/> answers to records settled as it were right.</param>
/// <param name="Judged">How many answers were judged: the last 30, or as many as there were.</param>
/// <param name="Unjudged">How many more records settled as it keep an answer that nothing says was right or wrong: the
/// record names no settlement kind for the attribute, or one that does not tell. When every record of a value is counted
/// here, <paramref name="Right"/> and <paramref name="Judged"/> are 0 and say nothing about it.</param>
/// <param name="Before">How many of the records with a value for the attribute were settled before the first settled as
/// this one.</param>
/// <param name="Since">How many were settled from that first one on, itself among them. While <paramref name="Before"/> is
/// the larger, most of what the memory holds was settled when the value was not yet in use.</param>
/// <param name="GivenInstead">The answer most often given in its place among them; null when none was wrong, or no record
/// kept the answer.</param>
[Experimental(Stability.WatchRealized, UrlFormat = Stability.Url)]
public sealed record RealizedValue(
    string Value, int Right, int Judged, int Unjudged, int Before, int Since, string? GivenInstead = null);

/// <summary>Why a tuning no longer stands.</summary>
[JsonConverter(typeof(StaleConverter))]
public abstract record Stale
{
    private protected Stale()
    {
    }

    /// <summary>Chosen by another version of the core.</summary>
    /// <param name="Chosen">The version that chose it.</param>
    public sealed record Version(string Chosen) : Stale;

    /// <summary>A tuning carried from elsewhere (<see cref="Tuning.StaleCarried(Gil.Schema)"/>) was chosen on another score
    /// scale: its thresholds are on scores that mean something else here.</summary>
    /// <param name="Chosen">The scale it was chosen on; 0 when it did not record one.</param>
    /// <param name="Now">The scale of this core.</param>
    public sealed record Scale(uint Chosen, uint Now) : Stale;

    /// <summary>A setting the choice rests on changed.</summary>
    public sealed record Schema : Stale;

    /// <summary>What the choice was asked with changed — the target, the fewest answers, the kinds counted, the batches left
    /// out or the rule — or the tuning did not record it (written before it was).</summary>
    public sealed record Choice : Stale;

    /// <summary>The settled records grew or shrank by a tenth or more since the choice.</summary>
    /// <param name="Chosen">How many were settled when it was chosen.</param>
    /// <param name="Now">How many are settled now.</param>
    public sealed record Settled(int Chosen, int Now) : Stale;

    /// <summary>The settlements of <paramref name="Attribute"/> the choice counts grew or shrank by a tenth or more since
    /// the choice, while the records did not.</summary>
    /// <param name="Attribute">The attribute whose settlements changed.</param>
    /// <param name="Chosen">How many of its settlements counted when it was chosen.</param>
    /// <param name="Now">How many count now.</param>
    public sealed record AttributeSettled(string Attribute, int Chosen, int Now) : Stale;

    /// <summary>Of <paramref name="Attribute"/>'s last <paramref name="Judged"/> answers whose rightness came back, only
    /// <paramref name="Right"/> were — under the target less 0.15. A keeper watching says it
    /// (<see cref="SelectionOptions.WatchRealized"/>); a tuning alone never does.</summary>
    /// <param name="Attribute">The attribute whose answers fell short.</param>
    /// <param name="Right">How many of the window were right.</param>
    /// <param name="Judged">How many the window holds.</param>
    [Experimental(Stability.WatchRealized, UrlFormat = Stability.Url)]
    public sealed record Realized(string Attribute, int Right, int Judged) : Stale;
}

/// <summary>One attribute's counts of how its answers fared.</summary>
/// <param name="Decisions">Decisions asked about.</param>
/// <param name="Answered">Of them, answered (a trusted answer shown).</param>
/// <param name="Accepted">Answered and accepted as shown.</param>
/// <param name="Corrected">Answered and settled as another value.</param>
/// <param name="Rejected">Answered and turned down with no value settled.</param>
/// <param name="Filled">Answered and settled by the host on its own.</param>
/// <param name="Checked">Answered and checked by someone who did not see the answer.</param>
/// <param name="CheckedRight">Of the checks, those that agreed with the answer.</param>
/// <param name="Entered">Not answered, and entered by a person.</param>
/// <param name="EnteredOverAnswer">Answered, yet settled as entered with no answer in view — a host that reports its own
/// answers' acceptance as entry; left out of every other count, it should stay 0.</param>
/// <param name="AcceptedOther">Settled by a person who kept a suggestion that was not this decider's — left out of the
/// precision.</param>
/// <param name="CorrectedOther">Settled by a person as another value than a suggestion that was not this decider's — left
/// out of the precision.</param>
/// <param name="Promised">Answered with a promise.</param>
/// <param name="PromiseSum">The sum of those promises.</param>
/// <param name="RightWeight">The weighted count of right answers among those whose rightness is known, a check weighing
/// one ÷ its probability.</param>
/// <param name="JudgedWeight">The weighted count of answers whose rightness is known.</param>
/// <param name="FirstChecks">Answered and first settled as a check — the answer kept from view when the decision was
/// first settled; counted once each, not weighted.</param>
/// <param name="FirstChecksRight">Of the first checks, those that agreed with the answer.</param>
/// <param name="FirstChecksWithoutAnswer">First settled as a check with no answer kept on the record — it cannot be told
/// from a decision with no answer, so it is in no other count; it should stay 0.</param>
/// <param name="Audits">Checks that came after the decision's first settlement (the same id settled again, later) —
/// audits of the settler.</param>
/// <param name="PromiseDisplay">The answers accepted or corrected with their promise drawn at random to be displayed or
/// not, one entry per draw probability, lowest first.</param>
public sealed record AttributeUsage(
    int Decisions,
    int Answered,
    int Accepted,
    int Corrected,
    int Rejected,
    int Filled,
    int Checked,
    int CheckedRight,
    int Entered,
    int EnteredOverAnswer,
    int AcceptedOther,
    int CorrectedOther,
    int Promised,
    double PromiseSum,
    double RightWeight,
    double JudgedWeight,
    int FirstChecks,
    int FirstChecksRight,
    int FirstChecksWithoutAnswer,
    int Audits,
    IReadOnlyList<PromiseDisplay> PromiseDisplay)
{
    /// <summary>Of <see cref="Promised"/>, the answers whose promise was measured on records kept in another store
    /// (<see cref="Record.PromisesCarried"/>); what was measured on this store's own records is the whole less these.</summary>
    [JsonPropertyName("carried_promised")]
    public int CarriedPromised { get; init; }

    /// <summary>The promises' sum over <see cref="CarriedPromised"/>.</summary>
    [JsonPropertyName("carried_promise_sum")]
    public double CarriedPromiseSum { get; init; }

    /// <summary>The right weight of the answers made under a carried promise, as <see cref="RightWeight"/>.</summary>
    [JsonPropertyName("carried_right_weight")]
    public double CarriedRightWeight { get; init; }

    /// <summary>The right-or-wrong weight of the answers made under a carried promise, as <see cref="JudgedWeight"/>.</summary>
    [JsonPropertyName("carried_judged_weight")]
    public double CarriedJudgedWeight { get; init; }

    /// <summary>The mean promise of the answers made under a promise carried from another store; null when none was.</summary>
    [JsonIgnore]
    public double? CarriedPromise => CarriedPromised > 0 ? CarriedPromiseSum / CarriedPromised : null;

    /// <summary>The precision the answers made under a carried promise realized, among those whose rightness is known;
    /// null when none is.</summary>
    [JsonIgnore]
    public double? CarriedRealized => CarriedJudgedWeight > 0 ? CarriedRightWeight / CarriedJudgedWeight : null;

    /// <summary>The decisions not answered.</summary>
    [JsonIgnore]
    public int Abstained => Decisions - Answered;

    /// <summary>The share of decisions answered; null with no decisions.</summary>
    [JsonIgnore]
    public double? AnswerRate => Decisions > 0 ? (double)Answered / Decisions : null;

    /// <summary>The precision the answers realized, among those whose rightness is known; null when none is.</summary>
    [JsonIgnore]
    public double? Realized => JudgedWeight > 0 ? RightWeight / JudgedWeight : null;

    /// <summary>The mean promise of the answers made under one; null when none was.</summary>
    [JsonIgnore]
    public double? Promise => Promised > 0 ? PromiseSum / Promised : null;

    /// <summary>The share right among the first checks; null when there are none.</summary>
    [JsonIgnore]
    public double? FirstChecksRealized => FirstChecks > 0 ? (double)FirstChecksRight / FirstChecks : null;

    /// <summary>Settlements of decisions the host picked by a rule and had settled by someone who did not see the answer
    /// (<see cref="SettlementKind.Picked"/>). The first of a decision counts among <see cref="Decisions"/>, not answered;
    /// none counts in the precision.</summary>
    [JsonPropertyName("picked")]
    public int Picked { get; init; }

    /// <summary>Of <see cref="Picked"/>, those whose record keeps the answer, judged against it — how the picked
    /// decisions fared, apart from the precision.</summary>
    [JsonPropertyName("picked_judged")]
    public int PickedJudged { get; init; }

    /// <summary>Of <see cref="PickedJudged"/>, those that agreed with the answer.</summary>
    [JsonPropertyName("picked_right")]
    public int PickedRight { get; init; }
}

/// <summary>How the answers shown under one promise-display draw were settled, with the promise displayed and without
/// it.</summary>
/// <param name="Probability">The probability the promise was drawn to be displayed with.</param>
/// <param name="ShownAccepted">Accepted with the promise displayed.</param>
/// <param name="ShownCorrected">Corrected with the promise displayed.</param>
/// <param name="HiddenAccepted">Accepted with the promise not displayed.</param>
/// <param name="HiddenCorrected">Corrected with the promise not displayed.</param>
public sealed record PromiseDisplay(
    double Probability,
    int ShownAccepted,
    int ShownCorrected,
    int HiddenAccepted,
    int HiddenCorrected);

/// <summary>A reason as the core writes it: <c>{"version": {"chosen"}}</c>, <c>"schema"</c>, <c>"choice"</c> or
/// <c>{"settled": {"chosen", "now"}}</c>.</summary>
internal sealed class StaleConverter : JsonConverter<Stale>
{
    public override Stale Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
    {
        if (reader.TokenType == JsonTokenType.String)
        {
            return reader.GetString() switch
            {
                "schema" => new Stale.Schema(),
                "choice" => new Stale.Choice(),
                var other => throw new JsonException($"a stale reason is version, scale, schema, choice, settled, attribute_settled or realized, not {other}"),
            };
        }

        using var document = JsonDocument.ParseValue(ref reader);
        var reason = document.RootElement.EnumerateObject().Single();
        return reason.Name switch
        {
            "version" => new Stale.Version(reason.Value.GetProperty("chosen").GetString()!),
            "scale" => new Stale.Scale(
                reason.Value.GetProperty("chosen").GetUInt32(), reason.Value.GetProperty("now").GetUInt32()),
            "settled" => new Stale.Settled(
                reason.Value.GetProperty("chosen").GetInt32(), reason.Value.GetProperty("now").GetInt32()),
            "attribute_settled" => new Stale.AttributeSettled(
                reason.Value.GetProperty("attribute").GetString()!,
                reason.Value.GetProperty("chosen").GetInt32(),
                reason.Value.GetProperty("now").GetInt32()),
            "realized" => new Stale.Realized(
                reason.Value.GetProperty("attribute").GetString()!,
                reason.Value.GetProperty("right").GetInt32(),
                reason.Value.GetProperty("judged").GetInt32()),
            _ => throw new JsonException($"a stale reason is version, scale, schema, choice, settled, attribute_settled or realized, not {reason.Name}"),
        };
    }

    public override void Write(Utf8JsonWriter writer, Stale value, JsonSerializerOptions options)
    {
        switch (value)
        {
            case Stale.Schema:
                writer.WriteStringValue("schema");
                break;
            case Stale.Choice:
                writer.WriteStringValue("choice");
                break;
            case Stale.Version version:
                writer.WriteStartObject();
                writer.WriteStartObject("version");
                writer.WriteString("chosen", version.Chosen);
                writer.WriteEndObject();
                writer.WriteEndObject();
                break;
            case Stale.Scale scale:
                writer.WriteStartObject();
                writer.WriteStartObject("scale");
                writer.WriteNumber("chosen", scale.Chosen);
                writer.WriteNumber("now", scale.Now);
                writer.WriteEndObject();
                writer.WriteEndObject();
                break;
            case Stale.Settled settled:
                writer.WriteStartObject();
                writer.WriteStartObject("settled");
                writer.WriteNumber("chosen", settled.Chosen);
                writer.WriteNumber("now", settled.Now);
                writer.WriteEndObject();
                writer.WriteEndObject();
                break;
            case Stale.AttributeSettled settled:
                writer.WriteStartObject();
                writer.WriteStartObject("attribute_settled");
                writer.WriteString("attribute", settled.Attribute);
                writer.WriteNumber("chosen", settled.Chosen);
                writer.WriteNumber("now", settled.Now);
                writer.WriteEndObject();
                writer.WriteEndObject();
                break;
            case Stale.Realized realized:
                writer.WriteStartObject();
                writer.WriteStartObject("realized");
                writer.WriteString("attribute", realized.Attribute);
                writer.WriteNumber("right", realized.Right);
                writer.WriteNumber("judged", realized.Judged);
                writer.WriteEndObject();
                writer.WriteEndObject();
                break;
        }
    }
}
