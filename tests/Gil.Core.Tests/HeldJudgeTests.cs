using AwesomeAssertions;

namespace Gil.Core.Tests;

/// <summary>A judge outside Gil where a value to catch holds a record back (experimental).</summary>
public sealed class HeldJudgeTests
{
    private static readonly string[] Catch = ["high"];

    private static Schema Log(bool ask) => new("log",
    [
        new AttributeDefinition("template", AttributeRole.Observed),
        new AttributeDefinition("level", AttributeRole.Decided) with { MustCatch = Catch, AskWhenCaught = ask },
    ]);

    private static Record Line(int id, string template, string level) =>
        new($"r{id:0000}", DateTimeOffset.UnixEpoch.AddSeconds(id))
        {
            Values = new Dictionary<string, string> { ["template"] = template, ["level"] = level },
        };

    private static Record Judged(int id, string template, string shown, string settled) => Line(id, template, settled) with
    {
        Settlements = new Dictionary<string, SettlementKind> { ["level"] = SettlementKind.Correct },
        Suggested = new Dictionary<string, string> { ["level"] = shown },
        Sources = new Dictionary<string, Source> { ["level"] = Source.External },
        Scores = new Dictionary<string, double> { ["level"] = 0.7 },
    };

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AHeldRecordAsksTheJudgeOnlyWhereTheAttributeSaysSo(bool ask)
    {
        var schema = Log(ask);
        using var decider = new Decider();
        using var settled = SettledRecords.From(
            [.. Enumerable.Range(0, 299).Select(i => Line(i, "mixed", "low")), Line(299, "mixed", "high")]);
        decider.Put(schema, settled);
        using var record = OpenRecord.Open(schema, "new", DateTimeOffset.UnixEpoch.AddDays(1));
        record.Observe(decider, "template", "mixed");

        var held = record.Answer(decider).Single();
        held.Caught.Should().BeTrue();
        held.Answered.Should().BeFalse();
        (held.NeedsExternal is not null).Should().Be(ask);
        var flat = record.AnswerPartial(decider, "level", null);
        flat.Caught.Should().BeTrue();
        flat.NeedsExternal.Should().Be(ask);
        flat.Answered.Should().BeFalse();

        var judged = (await record.AnswerAsync(decider, new Fixed(), TestContext.Current.CancellationToken)).Single();
        judged.Answered.Should().Be(ask);
        judged.Candidates[0].Source.Should().Be(ask ? Source.External : Source.KeyMemory);
    }

    [Fact]
    public void TheCeilingOnMissedValuesRaisesTheThreshold()
    {
        var decisions = Enumerable.Range(0, 4_000).Select(i =>
        {
            var score = 0.5 + (0.5 * (i * 37 % 1_000) / 1_000.0);
            var settled = i % 20 == 0 ? "high" : "low";
            return new JudgedDecision(
                $"c{i:00000}", DateTimeOffset.UnixEpoch.AddSeconds(i), score, score >= 0.8 ? settled : "low", settled);
        }).ToList();

        var found = Replay.SelectHeldThreshold(Catch, decisions, new SelectionOptions(0.9, 30), 0.05);

        found.Chosen!.Threshold.Should().BeGreaterThan(found.Precision.Chosen!.Threshold);
        found.Chosen.Threshold.Should().Be(found.MissThreshold);
        found.MissPromise.Should().BeLessThanOrEqualTo(0.05).And.BeGreaterThanOrEqualTo(found.Missed!.Value);
        found.EffectiveToCatch.Should().Be(200);
    }

    [Fact]
    public void RecordsThatKeepTheJudgesScoreGiveTheHeldDecisions()
    {
        using var records = SettledRecords.From(
            [Judged(1, "mixed", "low", "high"), Judged(2, "mixed", "low", "high"), Judged(3, "calm", "low", "low")]);

        var held = Replay.HeldDecisions(Log(true), "level", records).Single();

        held.Should().Be(new JudgedDecision("r0002", DateTimeOffset.UnixEpoch.AddSeconds(2), 0.7, "low", "high"));
    }

    [Fact]
    public void WhatTheCoreRefusesIsAnArgumentException()
    {
        var at = DateTimeOffset.UnixEpoch;
        var options = new SelectionOptions(0.9, 30);
        var none = () => Replay.SelectHeldThreshold([], [], options, 0.05);
        var ceiling = () => Replay.SelectHeldThreshold(Catch, [], options, 1.0);
        var half = () => Replay.SelectHeldThreshold(Catch, [new("a", at, 0.5, null, "low")], options, 0.05);
        using var records = SettledRecords.From([]);
        var plain = new Schema("log", [new AttributeDefinition("level", AttributeRole.Decided)]);
        var unnamed = () => Replay.HeldDecisions(plain, "level", records);
        var asks = () => new Schema("log", [new AttributeDefinition("level", AttributeRole.Decided) with { AskWhenCaught = true }]);

        none.Should().Throw<ArgumentException>();
        ceiling.Should().Throw<ArgumentException>();
        half.Should().Throw<ArgumentException>();
        unnamed.Should().Throw<ArgumentException>();
        asks.Should().Throw<ArgumentException>();
    }

    private sealed class Fixed : IExternalJudge
    {
        public ValueTask<IReadOnlyList<ExternalCandidate>> JudgeAsync(
            AttributeDefinition attribute, IReadOnlyList<ObservedValue> evidence, CancellationToken cancellationToken) =>
            ValueTask.FromResult<IReadOnlyList<ExternalCandidate>>([new("low", 0.99, true)]);
    }
}
