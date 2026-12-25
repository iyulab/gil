# Build and test

Requires the .NET 10 SDK and a stable Rust toolchain: the `Gil` project copies the decision core's native library
from `target/debug`, so build it first.

```
cargo build -p gil-ffi
dotnet build Gil.slnx
dotnet test --solution Gil.slnx
```

`Gil` is packed only when given a folder with each runtime's library — `<folder>/<rid>/libgil_native.so`,
`libgil_native.dylib` or `gil_native.dll` — and packing fails when one is missing; the native workflow
(`.github/workflows/native.yml`) builds all eight and packs with them:

```
dotnet pack src/Gil/Gil.csproj -p:GilNativeRoot=<folder>
```

The form path's golden lives in `tests/fixtures/core`: `records.jsonl` holds made-up settled records, one per line
(values, sets, how each decided value was settled), and `golden.jsonl` what the decision core decides from them — the
key attributes, key concentrations, layer and coarse thresholds chosen on the first 200 records, then every suggestion for the rest, numbers
in their shortest round-trip form. Another implementation that follows [text-normalization.md](text-normalization.md) should write the same
lines byte for byte. `text.jsonl` does the same for the normalization alone: texts that exercise each of its steps,
with the normalized text, the key and the n-grams each makes, and `keys.jsonl` for the key memory alone:
what it ranks for each single-valued decided attribute of every later record, with the same settings.

The decision core is written in Rust under `crates/gil`, whose tests write these goldens (set `GIL_WRITE_CORE_GOLDEN`
to a directory to write the files afresh) and check them, and is published as
`iyulab-gil` on crates.io and PyPI (imported as `gil`). With a stable Rust toolchain:

```
cargo test
```

`cargo test` also checks `crates/gil-review` (`iyulab-gil-review`, imported as `gil_review`): the
statistics for checking decisions by hand — a seeded stratified sample, Neyman allocation, a stratified weighted
estimate with normal and bootstrap intervals, agreement between two reviewers. It depends on nothing, the decision core
included, and its golden is `tests/fixtures/review/golden.jsonl`, for a binding to reproduce.

Its .NET binding, `bindings/csharp/Gil.Review`, calls the crate through a flat C ABI
(`crates/gil-review-ffi`) and reproduces that golden bit for bit. Packing it takes the native library of each runtime
(`-p:GilReviewNativeRoot=<folder>`, one `<rid>/` subfolder per runtime), which the package carries under
`runtimes/<rid>/native/`. The workflow `.github/workflows/native.yml` builds both native libraries (this one and the
decision core's, below) for linux-x64/arm64, osx-x64/arm64 and win-x64/arm64, packs the binding with them, and runs a
consumer of the package on four kinds of runner; it publishes nothing. For the tests, build the native library first;
the test project copies it from `target/debug`:

```
cargo build -p gil-review-ffi
dotnet test --solution bindings/csharp/Gil.Review.slnx
```

The decision core has a C ABI of its own, `crates/gil-ffi` (native library `gil_native`; not published): handles for a
schema, settled records read once, a decider, an open record and an ask planner, with definitions and batch results as
JSON in the core's serde form and the answer asked for while a person types written into flat structures and caller
buffers. Its .NET binding, the `Gil` project (`src/Gil`), builds schemas and settled records as typed values
(`Schema`, `AttributeDefinition`, `Record`, with time as `DateTimeOffset`) or reads them as JSON, hands answers back typed
(`Answer`, with each candidate's evidence and, when asked, the lookup's `DecisionRecord`), reproduces the decision
golden and the ask planner's golden through it, and its threshold selections, tuning round trip and usage counts give
what the C ABI gives (`tests/fixtures/core/native/selections.json`). Calls that only read a handle may run on several
threads at once; a call that changes one needs it to itself, and is refused before it changes anything when the core's
contract rules it out — a failure after that marks what it was changing broken. Each library says which version of its
interface it speaks (`gil_abi_version`, `gil_review_abi_version`), and both .NET bindings check it before their first
call. The plumbing both C ABIs share — statuses, the last error, the panic guard — is `crates/ffi-support` (`iyulab-ffi-support`).

Its tests are `tests/Gil.Core.Tests`, run with the rest of `Gil.slnx` as above.

## The telemetry file

The telemetry file layout is a contract: analysis tools read it directly, so columns may be added but never
renamed or repurposed. `Writes_the_compatibility_fixture` produces a small synthetic store other
implementations can open to check they read the same layout (set `GIL_COMPAT_FIXTURE` to choose where).

The same contract is checked the other way on every build: judgments, traversal, prompts, the resolver (with and
without memory, including memory failures), shadows, promotion, deactivation, differentiation and tree files are
replayed from synthetic fixtures under `tests/fixtures/conformance`, which the reference implementation produced from a
made-up support task and a deterministic model. Set the matching `GIL_COMPAT_*` variable to replay a recorded run instead.
