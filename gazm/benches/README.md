# Measuring assembly

Run from the workspace root. The built-in workloads cover a small 6809
routine, a macro with 128 calls, and 1, 16 or 128 occurrences of one file
in distinct scopes. Each included file emits 32 copies of its own address. To include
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

The default workload builds the editor index for compatibility with earlier
measurements. Set `GAZM_BENCH_BATCH=1` to match CLI check, skipping
both the editor index and the source map. CLI builds requesting metadata
still produce the source map. These benchmarks have separate names such as
`stargate/rayon/batch/cached`. Neither mode writes files.

Cold uses `Assembler::assemble_once` and includes constructing and dropping
a fresh assembler. It no longer resets a just-created assembler. The OS file cache
and process-wide tables may be warm. Cached reassembles unchanged sources on
an existing assembler. The edit benchmark alternates a trailing newline
on the lexicographically first included leaf in memory and runs assemble()
with cache validation. It includes text replacement. Phase and heap
measurements cover the cold and cached cases.
Each workload runs with the serial frontend and the Rayon frontend.
For example, `stargate/cold` keeps the original serial name and
`stargate/rayon/cold` enables parallel lexing and parsing. Use the filter
`stargate/` for both or `stargate/rayon/` for Rayon alone. Save a new
baseline before comparing Rayon runs. To compare against an older serial
baseline, filter with `^stargate/(cold|cached)$`. Set `RAYON_NUM_THREADS`
to fix the pool size. The preflight warms the pool outside the timed loop.
With a full cache hit there may be no parsing work to distribute.

Cargo bench uses release optimisations with debug symbols in this workspace.
The separate `final` profile enables fat LTO. All runs use check mode with
in-memory output. They exclude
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
case, frontend and mode. Rayon case names include `/rayon`. The `threads`
field records pool capacity, not the number of busy workers. Times are
milliseconds. DHAT filenames use `-rayon` before the mode for parallel runs. The CLI also supports
`gazm -v --timings history.jsonl build gazm.toml` for per-target measurements
including output. The frontend phase `load_lex_parse` measures each batch
from source loading through indexed parsing. Rayon workers read uncached files,
build source snapshots and parse them. The coordinator resolves includes and
publishes results in discovery order outside that phase. AST conversion attaches
cached file trees and constructs occurrence links. Older builds charged
indexing to AST conversion or inline_includes. Compare total times.
Compiling includes sizing and emission.
Do not sum parent and child timings together. The CLI total covers timed
stages, excluding setup and teardown.

DHAT uses a separate executable. Total bytes include repeated allocations
and reallocations. Peak counts live allocations made during the measured
operation, excluding the pre-existing cache. Counts include cached frontend
nodes, all semantic arena slots (including
detached nodes), reachable semantic nodes and plan entries. Inline plan bytes
exclude vector spare capacity, bindings, and any other heap-backed payloads.
The syntax_bytes and view_bytes counters report vector capacity in cached
file trees and the assembly view respectively. These exclude nested heap
payloads and count each file once, regardless of include frequency.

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
