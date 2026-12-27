# Measuring assembly

Run from the workspace root. The two built-in workloads cover a small 6809
routine and a macro with 128 calls, each emitting 32 indexed words. To include
the Stargate main and sound boards, point GAZM_STARGATE at a local project
with gazm.toml and known-good roms/01 through roms/12 and roms/sound.bin.
Verify these before the first run and keep the same files for comparisons.

```sh
export GAZM_STARGATE=/absolute/path/to/stargate
(cd "$GAZM_STARGATE" && shasum -c roms.sha1)
cargo bench -p gazm --bench pipeline -- --test
cargo bench -p gazm --bench pipeline -- --save-baseline original --sample-size 40 --warm-up-time 1 --measurement-time 3
# After making changes, keep the same machine, toolchain and inputs.
cargo bench -p gazm --bench pipeline -- --baseline original --sample-size 40 --warm-up-time 1 --measurement-time 3
```

Criterion stores the named samples in target/criterion. Back them up before
cargo clean. Reusing --save-baseline original replaces the saved measurements.
Open target/criterion/report/index.html for plots when available.

Cold includes constructing and dropping a fresh assembler. The OS file cache
and process-wide tables may be warm. Cached reassembles unchanged sources on
an existing assembler, so it models a full cache hit, not a one-file edit.
Both run synchronously in check mode with in-memory output. They exclude
configuration parsing, file writes and loading reference binaries. Every
assembly must succeed. The preflight compares every output chunk byte for
byte for both paths outside the timed iterations.

## Attribution

```sh
mkdir -p target/profiles
GAZM_PHASES="$PWD/target/profiles/phases.jsonl" cargo bench -p gazm --bench pipeline -- --test
cargo bench -p gazm --bench heap
# Optional full allocation stacks, one file per case and mode
GAZM_DHAT_DIR="$PWD/target/profiles" cargo bench -p gazm --bench heap
```

GAZM_PHASES requires a new filename and records 21 separate samples per
case and mode. Times are milliseconds. The CLI also supports
`gazm -v --timings history.jsonl build gazm.toml` for per-target measurements
including output. Top-level stages include root cloning, root AST conversion
and lookup construction. Lexing includes read_source and lex_parse. Semantic
analysis includes inline_includes (including conversion of included trees)
and the remaining semantic passes. Compiling includes sizing and emission.
Do not sum parent and child timings together. The CLI total covers timed
stages, excluding setup and teardown.

DHAT uses a separate executable. Total bytes include repeated allocations
and reallocations. Peak counts live allocations made during the measured
operation, excluding the pre-existing cache. Counts include cached frontend
nodes, the nodes in the root clone, all semantic arena slots (including
detached nodes), reachable semantic nodes and plan entries. Inline plan bytes
exclude vector spare capacity, bindings, and any other heap-backed payloads.

## Expression evaluation

For per-build evaluator time and call counts, use a new output filename.

```sh
GAZM_PHASES="$PWD/eval.jsonl" cargo bench -p gazm --features eval-profile --bench pipeline -- --test
```

Each sample records `eval_calls` and `ms.expression_eval`. The timer covers
the public evaluator, including recursive operands, lookups and builtins.
These times overlap semantic processing, sizing and emission. Each top-level
attempt counts once, including unresolved references. Per-call clock reads
affect short evaluations, so compare overall speed with the feature disabled.
