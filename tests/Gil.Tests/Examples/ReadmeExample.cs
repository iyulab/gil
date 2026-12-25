// The code blocks of README.md and of docs/usage.md, docs/choosing.md and docs/tree.md, compiled here so that the
// documents break together with the API.
// ReadmeTests checks that every line of each document's code blocks appears here, in that document's order.
using System.Text.Json.Nodes;
using Gil;
using Gil.Fallback;
using Gil.Habits;
using Gil.Judge;
using Gil.Llm;
using Gil.Memory;
using Gil.Tree;
using Gil.Telemetry;
using Gil.Traverse;

namespace Gil.Tests.Examples;

internal static class ReadmeExample
{
    // The decision core (README "Usage"). The external judge is the tree judgment path's resolver and task, below.
    public static async Task DecisionCoreAsync(Resolver resolver, TaskDefinition task)
    {
        IReadOnlyList<Record> savedRecords = [];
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

        var judge = new ResolverJudge(resolver, new Dictionary<string, TaskDefinition> { ["team"] = task });
        var judged = await ticket.AnswerAsync(decider, judge);

        await KeepingAJudgeAsync(schema, saved, savedRecords, decider, ticket, team);
    }

    // A judge of your own (docs/usage.md). A class cannot sit inside a method, so the document's lines run on in the next one.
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

    static async Task KeepingAJudgeAsync(Schema schema, SettledRecords saved, IReadOnlyList<Record> savedRecords,
        Decider decider, OpenRecord ticket, Answer team)
    {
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

        var promise = team.Answered ? tuning.PromiseOf("team", team.Source) : null;
        // What was in view goes on the record it is settled on; the saved records are what the counts read.
        ticket.Settle(decider, "team", SettlementKind.Accept, DateTimeOffset.UtcNow, value: "network", shown: team, promise: promise);
        using var ledger = SettledRecords.From([ticket.Snapshot()]);
        var counts = Usage.Count(schema, ledger);

        using var keeper = new Keeper(keyed, options);
        keeper.Settle(decider, saved);
        keeper.Rechoose();

        // ... as records are settled ...
        using var settledNow = SettledRecords.From(savedRecords);
        keeper.Settle(decider, settledNow);
        if (keeper.Stale() is not null)
        {
            keeper.Rechoose();
        }

        using var chosen = keeper.Schema; // answer with this and the decider; keeper.Tuning.PromiseOf gives the promise

        var pooled = Replay.SelectLayers(schema, "team", saved, options with { TargetPrecision = 0.8, Rule = ThresholdRule.Pooled });
        var unprompted = Replay.SelectLayers(schema, "team", saved, options with { Counting = [SettlementKind.Enter] });

        ticket.Settle(decider, "team", SettlementKind.Check, DateTimeOffset.UtcNow, value: "network", probability: 0.05);
        var checkedLayers = Replay.SelectLayers(schema, "team", saved, options with { Counting = [SettlementKind.Enter, SettlementKind.Check] });

        var concentrations = Replay.SelectKeyConcentrations(schema, "team", saved);

        var panel = new CoarseLevel(new Dictionary<string, string> { ["network"] = "infrastructure", ["payments"] = "finance" });
        using var grouped = new Schema(schema.Name, schema.Attributes.Select(a => a.Name != "team" ? a : a with { Coarse = panel }));
        var coarse = Replay.SelectCoarse(grouped, "team", saved, options);

        var typing = Replay.SelectKeyFields(schema, "team", saved, options with { TypedLongest = 3 });
        var typedThresholds = typing.Typed?.Thresholds;   // TypedKeyThresholds, beside KeyFields and KeyThreshold
        var whileTyping = ticket.AnswerPartial(decider, "team", "ne");
    }

    // The tree judgment path (docs/tree.md).
    public static async Task TreeJudgmentPathAsync()
    {
        using var store = new SqliteTelemetryStore("gil.sqlite");
        using var chat = IronHiveChatModel.OpenAICompatible(new OpenAICompatibleOptions
        {
            BaseUrl = new Uri("http://localhost:8080/"),
            ApiKey = "",
            Model = "my-model",
            // Sent with every call. A server whose chat template reasons by default must be told not to: otherwise a
            // one-token judgment returns no label, and generation and slot filling spend their budget on reasoning.
            ExtraBody = new JsonObject { ["chat_template_kwargs"] = new JsonObject { ["enable_thinking"] = false } },
        });

        // Calls are priced in the unit you report (GPU milliseconds or dollars), with coefficients fitted for your server.
        var recorder = new CallRecorder(chat, new EnergyModel(Fixed: 120, PerFreshPromptToken: 0.7, PerCachedToken: 0, PerOutputToken: 15), store);

        using var embedder = IronHiveEmbeddingModel.OpenAICompatible(new OpenAICompatibleOptions
        {
            BaseUrl = new Uri("http://localhost:8081/"),
            ApiKey = "",
            Model = "my-embedding-model",
        });
        // Memory is a cache in front of the tree: if it fails, requests go on as misses (the trace keeps the error), and
        // the breaker stops a dead endpoint from adding its retries to every request.
        var remembered = new EmbeddingMemory(new EmbeddingRecorder(embedder, new EnergyModel(Fixed: 0, PerFreshPromptToken: 0.05, PerCachedToken: 0, PerOutputToken: 0), store));
        var memory = new CircuitBreakingMemory(remembered, cooldown: TimeSpan.FromSeconds(30));

        var resolver = new Resolver(
            new GreedyTraverser(new SingleTokenJudge(recorder)),
            new FallbackGenerator(recorder),
            new SlotFiller(recorder),
            sink: store,
            memory: memory,
            statistics: store,
            shadowEvidence: store);

        var tree = TreeYaml.Load("support.yaml").Root;
        // The last argument is the language support.yaml is written in: every prompt the task sends is worded in it.
        var task = new TaskDefinition("support", new TreeAnswerContract(tree), tree, new TaskPolicy
        {
            // No defaults: a judgment's probability is not a calibrated accuracy, and the right threshold depends on the task.
            Thresholds = new Thresholds(PerLayer: [0.7], Leaf: 0.9),
            FallbackScope = FallbackScope.Path,
            // Similarity scales differ between embedding models, so this has no default either; without it memory is off.
            MemoryThreshold = 0.9,
        }, PromptLanguage.English);

        var result = await resolver.ResolveAsync(task, "I lost my card");
        Console.WriteLine($"{result.Mode}: {result.Output}");
        await resolver.FeedbackAsync(task, result.TraceId, correct: true);

        using var lexical = new LexicalMemory();
        await MemoryReplay.From(store.FeedbackHistory("support")).ApplyAsync(lexical, "support", traceId: "startup");
        var offline = new Resolver(lexical, store);
        var bare = TreeYaml.Parse("id: root").Root;   // the tree is not used without models
        var answered = await offline.ResolveAsync(new TaskDefinition("support", new TextContract(), bare,
            new TaskPolicy { Thresholds = new([1.0], 1.0), MemoryThreshold = 0.5 }, PromptLanguage.English), "I lost my card");

        await remembered.RebuildAsync(task.Name, store.FeedbackHistory(task.Name), traceId: "startup");
        await MemoryReplay.From(store.FeedbackHistory(task.Name)).ApplyAsync(memory, task.Name, traceId: "rebuild");

        var proposer = new RepeatedOutputProposer(
            new PromotionPolicy(MinSupport: 3),
            store.JudgeEnergyByNode(task.Name),
            JudgeCostModel.Fit(store.JudgeCostSamples(task.Name)));
        var review = Promotion.Review(tree, proposer.Propose(tree, store.PromotionCandidates(task.Name)));
        File.WriteAllText("support.proposed.yaml", review.After);
        store.RecordPromotionRound(task.Name, atIndex: store.Usage(task.Name).Total, review.Applied);
        store.RecordReview(task.Name, ReviewKind.Promotion, review.Proposals[0].Habit.Id, ReviewDecision.Rejected, "same as billing-refund");

        var fitted = EnergyModel.Fit(store.ServerTimeSamples("my-model"));

        var stats = store.Stats(task.Name, window: 100, pricing: fitted, tree: tree);
    }
}
