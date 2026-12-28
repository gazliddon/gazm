# Stargate check performance and worker experiment

## Measured revisions

Gazm commit `69a8f1e` includes the optional disk cache from `4d0d848`,
batch optimisations and concurrent target scheduling. The measurements used
sibling crates `ee8f6b8` and the Stargate fixture at `b611933` on Apple
silicon with a release build and the default Rayon pool. No daemon is
required. These are local measurements, not portable timing guarantees.

## CLI measurements

Median elapsed milliseconds over 80 measured invocations per case, after
three warm-ups. The harness shuffled cases each round, started a fresh
process, captured output and waited for exit. Both main and sound targets
ran with configured references. The OS file cache could be warm.

| Operation | Milliseconds |
| --- | ---: |
| Check, disk cache disabled | 12.77 |
| Check, empty disk cache | 13.51 |
| Check, warm disk cache | 11.69 |
| Check, edit to scanner_msg.gazm (8 KB) | 11.78 |
| Check, edit to text.gazm (75 KB) | 12.19 |
| Build, disk cache disabled | 14.50 |
| Build, warm disk cache | 13.48 |

For the edit cases, append a newline before timing, then restore the file and
repopulate its entry outside the timed interval. Only the changed file
missed. The main target reused 23 of 24 trees and sound reused both. The
cache occupied about 1.8 MiB. All 13 ROMs matched the fixture checksums.

In a separate 30-pair run, the main target's median
`phases_ms.load_lex_parse` fell from 2.59 to 1.50 ms. The warm CLI check
saved about 1.08 ms overall. Serialisation adds work on a cold run, so
the cache is opt-in.

### Repeating the comparison

Build with `cargo build --release -p gazm`. In a disposable Stargate copy,
use that binary for all runs. Start with no `.gazm/ast-v1/` directory.
Time commands without tracing, then use a separate run to inspect counters.

```sh
gazm check
gazm check --ast-cache
gazm check --ast-cache
gazm build --ast-cache
shasum -c roms.sha1
gazm check --ast-cache -v --timings check.jsonl
```

Read `ast_cache_hits` for disk hits. A file can count as an in-memory
token miss, load successfully from disk and then count as a token hit
during dependency discovery. The two token counters alone cannot
distinguish a disk hit from parsing. For single-target in-process timings
see the [Criterion guide](../gazm/benches/README.md). Those benchmarks
exclude process startup and output writes.

## Persistent worker experiment, paused

A separate release prototype served one project over stdin/stdout. The
parent started it once and closed its input to stop it. Each request reread
the configuration and compared source bytes, then ran both targets with
fresh assembly state. It retained source snapshots and immutable per-file
trees, removed files outside the current include graph and dropped failed
caches. The estimated 64 MiB limit per target covered text and tree arenas
only. It did not bound total process memory.

The worker checked Stargate 10,000 times. Half the requests left the files
unchanged. The other half alternated edits to the two files above. Timings
include sending a request and decoding the JSON response. They exclude
editing the source, worker startup and launching a separate CLI client.

| Request | Median ms | 95th percentile ms |
| --- | ---: | ---: |
| Unchanged | 5.38 | 5.95 |
| Small edit | 5.49 | 6.08 |
| Large edit | 6.32 | 6.91 |
| Clear caches and check, 80 additional requests | 7.70 | 9.54 |

The main target retained 24 trees and sound retained two. Sampled resident
memory rose from 31.95 MiB after the first check to 45.55 MiB after 2,000
and 48.08 MiB after 10,000. The run did not establish leak freedom.

A separate two-file test changed the include filename and label on every
request. Reusing the original assembler without eviction had retained 501
trees after 500 changes. The prototype held two trees and two snapshots
after 10,000 changes. RSS was 7.69 MiB from sample 2,500 onwards. The
worker also recovered after syntax errors, a missing include and bad TOML.

If revisiting this experiment, measure live allocations separately from
allocator retention, exercise large-to-small project changes, and test
resource limits, idle shutdown, restart and diagnostic parity. The eviction
logic and measurements belong to the prototype only. No worker code is in
the release tree.

## Literal folding experiment

A separate release experiment on the M5 Max used the Stargate main target
after the source map and label resolution changes. A temporary trace matched
top-level evaluator calls by AST node ID across sizing and emission. Repeated
visits to the same node count separately. Of 6,115 sizing calls and 11,370
emission calls, 3,441 paired across passes (3,217 distinct nodes).

| Paired operand | Calls |
| --- | ---: |
| Label | 3,296 |
| Arithmetic containing a label or the program counter | 143 |
| Single integer literal | 2 |
| Literal-only arithmetic | 0 |

The prototype folded integer literal arithmetic and unary minus during parsing.
The uninstrumented comparison alternated release binaries with 18 Rayon
threads. The first two rows sum the timed assembly stages for each sample
before taking the median (84 samples per variant). The CLI medians cover
64 fresh processes per variant, including both targets.

| Median milliseconds | Original | Folding |
| --- | ---: | ---: |
| Cold assembly stages | 5.075 | 5.101 |
| Cached assembly stages | 2.901 | 2.917 |
| CLI check | 11.09 | 11.13 |
| CLI build | 13.12 | 13.19 |

Neither folding nor a separate fast path for numbers and resolved label IDs
gave a repeatable improvement. Both prototypes were removed. A cache keyed
only by node ID would also risk stale loop indices, macro arguments, forward
references and PC-relative values. Revisit folding if a workload repeatedly
evaluates substantial literal-only expressions.

## CLI setup and worker startup

On the M5 Max, a temporary instrumented release build measured both
Stargate targets with an 18-thread Rayon pool. The Python harness launched
a new process from the fixture directory with captured output. Across 80
checks, the median interval before Rust entered main was 3.15 ms. This
includes launcher overhead. Changing how the harness spawned the process
reduced it to 2.00 ms. The interval from the last marker in main until the
parent regained control was 0.79 ms. Clap took 0.10 ms, config and option
loading took 0.24 ms, and target dispatch took 0.03 ms.

The original first build immediately reset its new assembler. On the main
target, constructing it took 0.34 ms including 0.29 ms reading references.
Resetting took another 0.23 ms including 0.20 ms rereading those files.
The sound target runs concurrently. These intervals overlap across targets.

For the 23-file include batch, 35 fresh checks per mode with
`frontend-profile` measured a median 170 µs before the first job started
with lazy Rayon initialisation. Starting the pool on the coordinator while
targets loaded reduced this to 22 µs. Starting an extra thread during
config loading yielded 23 µs and added overhead to small single-file
projects. Single-target commands keep lazy initialisation.

The following medians use uninstrumented release builds, with 96 fresh
invocations per command and variant in shuffled order. Each build wrote
both metadata bundles and all 13 ROMs, verified outside the timed region.

| Variant | Check (ms) | Build (ms) |
| --- | ---: | ---: |
| Original | 11.213 | 13.131 |
| Single initialisation and fewer copies | 11.092 | 12.968 |
| Plus coordinator pool startup | 10.921 | 12.848 |

## Scheduling uneven include batches

The main source determines which files are ready together. Forcing every
oversubscribed batch into a largest-first queue slowed Stargate on the
18-worker M5 Max. Its three largest includes already appear among the first
18 files. The adaptive policy keeps the regular Rayon iterator for this case.

To exercise the other case, a synthetic 6809 root included 36 files.
Each repeated a pair of immediate instructions (`lda #5` and `adda #3`).
The first 33 files repeated the pair 45 times and the last three repeated
it 3,200 times. Median release CLI check times in milliseconds, with
alternating versions and 64 measured Stargate or 40 synthetic runs each:

| Fixture | Workers | Original | Adaptive |
| --- | ---: | ---: | ---: |
| Stargate | 18 | 11.31 | 11.27 |
| Uneven | 18 | 8.80 | 8.32 |
| Uneven | 6 | 8.46 | 7.90 |
| Uneven | 4 | 8.61 | 8.04 |

In separate profiled runs with 18 workers, all three large synthetic files
had started by 0.23 ms into the batch, down from 0.78 ms. Byte length is
only a proxy for parsing cost. The queue affects dispatch, and cannot
guarantee exact start or completion order.

## Startup, cleanup and assembly tree attachment

After adaptive scheduling, 80 fresh release checks of both Stargate targets
on the M5 Max (18 Rayon workers) measured median intervals of 0.10 ms for
Clap, 0.25 ms for configuration, 0.02 ms for dispatch, 0.28 ms for reference
reads on the main target and 0.31 ms for dropping its assembler. The last
marker in main preceded the parent regaining control by 0.75 ms. The Python
launcher took 3.14 ms to reach main when setting the working directory per
child. Starting in the fixture directory with close_fds=False reduced that
interval to 1.95 ms. Compare only runs with the same launch method.

The assembly view shares parsed payloads. During dependency discovery we
count nodes once per reachable file to reserve space for links and slots.
Repeated includes can grow those arrays. Checking the 32-bit ID range once
per file lets the attachment loop shift one-based links directly.

Across 80 fresh checks per variant with timing enabled, median AST conversion
fell from 209 to 54 µs. A separate intermediate build with reservation alone
took 159 µs. With timing disabled and the second launcher, 500 shuffled
checks per variant gave median wall times of 9.65 and 9.61 ms. Shorter runs
varied in direction, so the end-to-end gain is inconclusive.

## Tempest 2000

See [local validation](PROJECT_STATUS.md#tempest-2000-local-validation) for
the 12-target fixture. On the M5 Max with 18 Rayon workers, 100 shuffled
fresh processes per command and variant after warmup gave these
median times in milliseconds. The baseline used Gazm 314a5fb and crates
e8827a9. The current build included working changes in both repositories.
Both used the release profile, the same input files and normal filesystem
caching. Fixture preparation and ROM comparisons were outside the timer.

| Project | Baseline check | Current check | Baseline build | Current build |
| --- | ---: | ---: | ---: | ---: |
| T2K | 29.435 | 22.573 | 29.919 | 22.856 |
| Stargate | 11.988 | 9.774 | 13.679 | 11.599 |

T2K writes separate section and GPU binaries without metadata. Stargate
writes 13 ROMs and two metadata bundles. Compare revisions within a row.

### 68000 operand parsing and opcode lookup

On the same 12-target fixture, the immediate baseline is the working release
build before changing the 68000 backend. Both binaries used 18 Rayon workers.
The validator ran 100 shuffled checks and builds per version after five
warmups. Separate timing runs measured the main target's frontend (40 runs)
and the root file alone with `frontend-profile` (30 runs).

| Median (ms) | Before | After |
| --- | ---: | ---: |
| Root parser, instrumented | 9.93 | 4.90 |
| Main target load, lex and parse | 15.36 | 9.51 |
| All targets check | 22.55 | 16.76 |
| All targets build | 22.88 | 16.99 |

The root is a single 19,031-line file, so other workers cannot share its
parse. Recognising registers before building expressions, borrowing token
text and candidate rows, and selecting aliases from already parsed operands
reduced root node insertions from 61,851 to 45,992 and name interning calls
from 24,396 to 10,146. These counts include speculative work. Both builds
passed the same byte comparisons described above.

### Token positions in source order

Logos returns spans in byte order. The lexer now walks the existing line
ranges once, using the token start to handle multiline tokens, and writes
retained tokens directly into the parser's vector. Random position queries
still use the source library's indexed lookup. In frontend profiles,
`lex_ns` now includes token positions. The legacy `token_positions_ns`
field stays zero. Sum the two fields when comparing across versions.

For the 91,351 tokens in the T2K root, 30 profiled runs per variant gave
median combined lexer and position times of 2.84 ms originally, 1.93 ms
with a forward line cursor, and 1.44 ms with direct token construction.
Root parsing stayed near 4.9 ms.

With the 68000 improvements already present on both sides, 100 shuffled
fresh release processes per version and command on the M5 Max with 18
Rayon workers gave these median wall times in milliseconds.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K | 16.63 | 15.08 | 16.84 | 15.39 |
| Stargate | 9.86 | 9.95 | 11.79 | 11.82 |

Stargate's smaller files run concurrently. The small differences in its
wall times were within run-to-run variation.

### Shared target workers

Multi-target assembly now shares Rayon's worker limit with file parsing.
The earlier coordinator startup measurements above describe the preceding
thread-per-target implementation. With 18 Rayon workers on the M5 Max, 100
shuffled fresh release processes per command and version gave these median
wall times in milliseconds.

| Project | Check before | Check pooled | Build before | Build pooled |
| --- | ---: | ---: | ---: | ---: |
| T2K | 14.982 | 15.242 | 15.347 | 15.450 |
| Stargate | 9.675 | 9.665 | 11.494 | 11.486 |

The benefit is bounded concurrency. The earlier T2K build launched 12
additional target threads regardless of the Rayon setting. With four
workers, a scheduling experiment measured 16.78 ms for a pooled T2K check
in configuration order and 15.09 ms when prioritising large roots. With
one worker, assembly now runs serially across targets as well as files.

### Parallel statements within a file

Compared with the pooled release build using the same main-first T2K
configuration, 100 shuffled fresh invocations per command and version on
the M5 Max gave these median wall times in ms. Rayon selected 18 workers
with no worker-count override. Neither build used the disk AST cache.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K | 15.610 | 12.483 | 15.755 | 12.597 |
| Stargate | 10.062 | 10.038 | 11.685 | 11.759 |

T2K's 91,351-token main file benefits from splitting. Stargate's largest
file has 9,066 tokens, so it still uses only file-level parallelism. Its
wall-time differences were within the observed variation.

For T2K, 4,096 and 8,192 token batch budgets produced similar frontend
times. The 16,384 budget left fewer useful jobs. Gazm uses 8,192 tokens
per job with at least two jobs. A separate profiled run of the main
target measured 1.58 ms for root batch parsing including partitioning
and local arena completion, plus 0.42 ms to assemble the ordered tree.
Batch arenas briefly coexist with the final tree. Errors or a multiline
statement crossing a cut can cost an extra parse. Use `--no-async` for
serial comparisons.

### Semantic traversal and 68000 extension words

The definition walk now collects work for the later symbol and macro passes.
The 68000 emitter stores up to four extension words inline per instruction.
Compared with the parallel statement parser alone, 100 shuffled fresh release
invocations per command and version on the M5 Max gave these median wall
times in ms. Rayon chose the worker count. The disk AST cache was off.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K | 12.083 | 11.624 | 12.232 | 11.796 |
| Stargate | 9.917 | 9.765 | 11.741 | 11.726 |

Stargate build times were effectively unchanged. Both builds matched all
13 Stargate ROMs and the 117,210 available T2K reference bytes. The T2K
archive still lacks 5,808 bytes of graphics inputs.

### Parallel lexing of large sources

Compared with the semantic traversal and extension word changes above,
100 shuffled fresh release processes per command and version on the M5 Max
gave the following median wall times in ms. Rayon selected the worker count.
The disk AST cache was off. Both versions matched all 13 Stargate ROMs and
117,210 T2K reference bytes, excluding the two missing graphics inputs.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K | 11.365 | 10.739 | 11.508 | 10.932 |
| Stargate | 9.493 | 9.475 | 11.268 | 11.291 |

In 30 separate profiled checks of the T2K main target alone, median lexing
time fell from 1.410 to 0.909 ms including masking, positions and joining
the token vectors. The partial vectors and final buffer briefly coexist.
16 and 32 KiB job budgets gave similar wall times. Gazm uses 32 KiB and
keeps files smaller than 128 KiB serial within their file worker to avoid
extra scheduling and copying on projects like Stargate. A serial retry
for a possible split token adds work, included in the reported lexer time.

### Source indexing and lazy hashes

On the M5 Max, 30 profiled fresh checks of T2K's main target alone reduced
median source construction time from 0.602 to 0.211 ms. This excludes
reading and UTF-8 validation. In a separate in-memory measurement on the
same file, copying took 6 µs, eager hashing 320 µs and line indexing 182 µs.
The new line index uses memchr and took about 100 µs in isolation.

The sibling grl-sources crate computes the source digest on first access.
Editor operations that compare hashes still pay for the first read of each
snapshot. The optional disk AST cache uses its own unchanged XXH3 key.

For the full projects, 100 shuffled fresh release invocations per command
and version gave these median wall times in ms with the default Rayon pool
and disk AST cache disabled. Compare the paired runs within this table.
The baseline includes parallel lexing. Stargate differences were small
relative to run-to-run variation.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K | 11.094 | 10.810 | 11.332 | 11.018 |
| Stargate | 9.710 | 9.727 | 11.513 | 11.544 |

### Streaming tokens into the statement parser

Compared with the lazy-hash release above, 100 shuffled fresh processes per
command and version on the M5 Max gave the following median wall times in
ms. Rayon selected the worker count and the disk AST cache was off.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K | 10.531 | 9.999 | 10.773 | 10.217 |
| Stargate | 9.908 | 9.907 | 11.768 | 11.818 |

T2K check is close to 10 ms and varies across runs. Stargate files are
below the streaming threshold. Both builds matched all 13 Stargate ROMs
and the 117,210 available T2K reference bytes.

In 30 separate profiled checks of the T2K main target, median file time
fell from 3.293 to 2.547 ms. The previous lexer and parser medians were
0.887 and 1.519 ms. The combined stage took 1.503 ms. The new
`streaming_ns` field counts wall time for streaming attempts, including
discarded work. Separate lexer and parser times cover the conventional
path and any retry. The final tree merge remains in `arena_finish_ns`.
Both versions reported 91,351 tokens, 45,992 node additions and 10,146
intern calls. A separate equality check matched the complete 45,993-node
tree including its root against serial parsing.

### ROM and metadata output timings

Use `gazm -v build` or inspect `phases_ms` in the JSON lines produced by
`gazm build --timings <file>`. The following are medians in ms from 100
fresh release processes per configuration on the M5 Max, with the default
Rayon pool, existing output directories and the AST disk cache off.

| Main target | Stargate | T2K |
| --- | ---: | ---: |
| Compile including emission | 1.955 | 1.799 |
| Emission within compile | 1.104 | 0.885 |
| ROM extraction within emission | 0.007 | 0.005 |
| Writing files total | 1.657 | 0.161 |
| ROM output including preparation | 0.735 | 0.161 |
| Checksums | 0.049 | — |
| Parallel metadata encoding | 0.548 | — |
| Bundle concatenation | 0.109 | — |
| Metadata file write | 0.191 | — |

Stargate's 12 main ROMs took 0.039 ms for directory setup, 0.005 ms
to prepare write jobs and 0.679 ms for the parallel write batch including
scheduling. The write timings cover filesystem calls without an explicit
sync to durable storage. The sound target wrote its ROM and metadata in
0.318 ms total and ran concurrently with the main target.

The target header took 0.004 ms to construct. Within `metadata_encode`,
one job took 0.050 ms to snapshot the map, 0.169 ms to serialize it and
0.227 ms to encode its header and copy the payload into the envelope.
The other took 0.479 ms to serialize symbols and 0.045 ms to wrap them.
The measured symbol work took longer in all 100 samples. These jobs
overlap. Use the enclosing duration for wall time. The workers return
durations to the target thread because the report is thread-local.

To estimate source map generation without timing each instruction, compare
emission with metadata enabled and omitted from the same build configuration.
The Stargate main target measured 1.104 versus 0.887 ms, a difference of
0.217 ms. This is separate from the snapshot and serialization costs.
Reference loading took 0.220 ms before compilation. Byte comparisons happen
inside emission on both check and build. Checks with and without configured
ROM references measured 0.886 and 0.903 ms for emission, so the comparison
cost was too small to resolve here.

Separate fresh-process trials without timing output gave median check/build
times of 9.444/11.218 ms for Stargate and 10.083/10.229 ms for T2K. The
preceding release measured 9.424/11.244 and 10.060/10.254 ms respectively.
Each pair used 100 shuffled runs per command and version.

### Overlapping ROM writes with direct metadata encoding

On the M5 Max with the default Rayon pool, 80 shuffled fresh release
builds per variant gave these Stargate medians in ms. The writing column
comes from separate runs with timings enabled and covers the main target.

| Variant | CLI build | Writing |
| --- | ---: | ---: |
| Previous release build | 11.455 | 1.589 |
| Direct encoding alone | 11.125 | 1.285 |
| Overlap with borrowed parallel ROM writes | 11.496 | 1.388 |
| Direct encoding and overlap with parallel ROM writes | 10.870 | 1.045 |
| Direct encoding and overlap with one ROM writer per target | 10.790 | 0.731 |

The final writer serializes directly into each envelope, fills in lengths,
then appends the symbol envelope to the source buffer. Median bundle assembly
fell from 0.107 to 0.021 ms. ROMs are borrowed directly, so the old
`rom_prepare` phase for cloning buffers is gone. `write_roms` combines
directory setup and write time. It overlaps `metadata_encode` and
`metadata_bundle`. Use `writing_ms` for the elapsed output stage.

A separate comparison of 100 shuffled invocations per command and release
gave the following wall times. The disk AST cache was disabled.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| Stargate | 9.800 | 9.927 | 11.643 | 10.922 |
| T2K | 10.161 | 10.305 | 10.414 | 10.518 |

T2K uses ROM-only targets. Two trials with sequential writes on every
target increased its build median by 0.066 and 0.097 ms. The final version
retains parallel writes for distinct ROM-only destinations. The small
change in T2K build time in the table was comparable to the change in
check time, which bypasses the writer. All 13 Stargate ROMs, 13,290
instruction boundaries, 4,296 scoped symbol names and values, and 117,210
available T2K bytes matched the baseline or reference.

### JRISC and 68000 parser pass after 83c01c4

JRISC now borrows register names and macro bodies, writes substitutions
directly into the output, indexes opcodes and checks each branch condition
once. The 68000 classifier reuses the instruction table. The parser checks
the mnemonic directly for MOVEM and avoids capturing unused operand spans.
A separate shortcut for bare symbol operands showed no gain and was dropped.

Release CLI medians in ms over 100 fresh processes per variant, with
automatic Rayon worker selection and no persistent AST cache. Builds
include output writes. The GPU-only run uses the nine JRISC targets from
the T2K fixture in their original relative order.

| Workload | Before | After |
| --- | ---: | ---: |
| T2K GPU-only check | 5.692 | 4.892 |
| T2K check | 10.178 | 9.869 |
| T2K build | 10.399 | 10.053 |
| Stargate check | 9.744 | 9.840 |
| Stargate build | 10.866 | 10.858 |

Separate frontend-profile runs (50 samples per variant) measured the GPU
group and the main 68000 target independently. Summed JRISC parse time
fell from 7.278 to 4.571 ms across concurrent jobs. The slowest GPU
frontend including preprocessing fell from 2.293 to 1.309 ms. Main.s
streaming lexing and parsing fell from 1.519 to 1.467 ms. The main
frontend including includes still took 3.280 ms, limiting how much
faster GPU parsing can improve the whole project.

All nine expanded GPU sources matched the old expander byte for byte.
All 13 Stargate ROMs and the 117,210 available T2K reference bytes matched.
The source archive lacks DIGITS.S and OBJ2D.DAT (5,808 bytes).

### T2K semantic analysis, sizing and emission

Compared the preceding parser build against the same release configuration
with automatic Rayon scheduling and the persistent cache disabled. The
isolated main 68000 target gave these medians in ms over 75 timed checks
per executable after five warmups.

| Phase | Before | After |
| --- | ---: | ---: |
| Semantic analysis | 0.968 | 0.890 |
| Scope assignments (within semantic analysis) | 0.338 | 0.265 |
| Sizing | 0.881 | 0.716 |
| Emission | 0.899 | 0.760 |
| Compilation including plan teardown | 1.800 | 1.504 |

The 68000 sizer uses diagnostic-free probes for branch and MOVEQ choices
and moves owned operands into fixups. Plan entries store an optional
one-based fixup index in one word. File-backed labels can be replaced
without first cloning their old text. The companion grl-symbols change
uses a single map entry lookup for new names and allows Gazm to reserve
the root name table when all assignments share that scope.

Word, long and quad writes use the common byte-slice writer. A complete
in-bounds write can use one copy. Read-only memory, watches, reference
ROMs and partial writes keep the individual byte checks and failure order.

Two separate trials of 100 fresh processes per command and executable
gave these CLI medians in ms. Builds include file writes.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K trial 1 | 9.927 | 9.551 | 10.124 | 9.773 |
| T2K trial 2 | 9.916 | 9.540 | 10.164 | 9.802 |
| Stargate trial 1 | 9.900 | 9.905 | 11.033 | 11.148 |
| Stargate trial 2 | 9.813 | 9.921 | 10.853 | 10.940 |

Stargate uses reference checking and does not use the block copy.
A separate profiling run showed about 0.03 ms more emission time and
0.13 ms more frontend time. The source of the small CLI slowdown is
unconfirmed. All 13 Stargate ROMs and 117,210 available T2K bytes
matched. The same 5,808 missing T2K bytes remain excluded.

### Stargate 6809 and 6800 parser pass

The assembler uses the 6809 mnemonic and instruction ID database without
constructing the emulator's dense decode table. A test compares both
lookup paths for every 16-bit opcode. Register-pair and register-set
instructions are single-mode rows, so their grammar can be selected
without two addressing-mode hash lookups per operand. Immediate operands
skip the scan for an indexing comma.

The 6800 parser borrows lowercase mnemonics, reads registers from token
slices and looks up relative branches once. The startup path consumes the
parsed ISA and the opcode index refers back to the original mode data.
The tests check all 256 entries and mixed-case indexed assembly.

Medians from 60 profiled release checks per executable, in ms. Summed
parse times include waits for shared table initialization across concurrent
file jobs. Frontend wall time measures the elapsed time per target.

| Target | Summed parse before | Summed parse after | Frontend before | Frontend after |
| --- | ---: | ---: | ---: | ---: |
| Stargate main (6809) | 19.202 | 15.504 | 2.350 | 2.152 |
| Stargate sound (6800) | 0.905 | 0.753 | 1.095 | 0.944 |

Separate release CLI medians for 100 fresh processes per command and
executable with default Rayon workers, no disk AST cache and writes
included in build. The baseline includes the preceding semantic and
emission work. A trial starting both ISA initializers on spare workers
saved only another 0.027 ms on the Stargate build, so scheduling is unchanged.

| Project | Check before | Check after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| Stargate | 9.684 | 9.447 | 10.817 | 10.518 |
| T2K | 9.357 | 9.476 | 9.613 | 9.656 |

All 13 Stargate ROMs and 117,210 available T2K bytes matched. T2K does
not use either backend and remains below 10 ms on both median commands.

### Build-time 6809 and 6800 instruction tables

The emulator build scripts read the bundled opcode JSON and emit Rust
tables into Cargo's OUT_DIR alongside the existing executor macros.
Edit the source JSON and rebuild to change the tables. Neither bundled
JSON document appears in the release executable. The measured binary
shrank from 9,313,848 to 9,177,848 bytes.

The 6809 parser looks up canonical instruction IDs by mnemonic and mode.
The generated direct-page index uses the same preferred-encoding rules as
the generic reader. The decoder indexes the original instruction order
and maps gaps to the unknown row. The 6800 has 256 generated rows and
a mnemonic lookup shared by all modes of each instruction.

The parsers no longer deserialize either bundled ISA at startup. Owned
instruction data is still initialized on first use. The 6800 caches mode
maps and register sets per mnemonic, and the 6809 caches individual rows.
Full 6809 metadata requests can still materialize the generic indexes
from generated rows. Explicitly supplied custom databases remain supported.

Medians in ms against the previous release binary with automatic Rayon
scheduling and no persistent AST cache. Frontend measurements use 60
profiled checks. CLI measurements use 100 fresh processes per executable
and command, including output writes for builds.

| Measurement | Before | After |
| --- | ---: | ---: |
| Stargate 6809 frontend | 2.175 | 2.127 |
| Stargate 6800 sound frontend | 0.954 | 0.742 |
| Stargate check | 9.435 | 9.262 |
| Stargate build | 10.511 | 10.399 |
| T2K check | 9.387 | 9.396 |
| T2K build | 9.616 | 9.557 |

The two Stargate targets run concurrently, so frontend savings do not
add directly to CLI savings. Tests compare the generated tables with the
source definitions, including all 256 6800 opcodes and all 65,536 6809
decoder inputs. All 13 Stargate ROMs and the available 117,210 T2K bytes
matched. The 5,808 bytes absent from the T2K source archive remain excluded.

### Reference ROM range cache

During emission a cursor remembers the physical interval covered by the
first matching reference, including gaps where no ROM is defined. Earlier
declarations clip the interval on both sides so that jumps, reverse writes
and overlapping ROMs retain declaration order. Adding a reference resets
the cursor. The full-image comparison uses a separate local cursor.

The release comparison used automatic Rayon scheduling and no persistent
AST cache. The emission median covers 80 timed main-target checks. CLI
medians cover 100 fresh processes per command and executable, including
file writes for builds. Times are in ms.

| Measurement | Before | After |
| --- | ---: | ---: |
| Stargate main emission | 0.974 | 0.934 |
| Stargate check | 9.409 | 9.318 |
| Stargate build | 10.420 | 10.354 |
| T2K check | 9.463 | 9.454 |
| T2K build | 9.688 | 9.640 |

The small CLI changes overlap normal run-to-run variation. Separate
experiments with parallel reference loading and whole-block comparisons
showed no consistent additional benefit. Reads stay sequential and writes
still check each byte. Regression tests cover overlaps, backward seeks,
logical vs physical error addresses, gap invalidation and patching an
editor mismatch. All 13 Stargate ROMs and 117,210 available T2K reference
bytes matched. The 5,808 missing T2K bytes remain excluded.

### Borrowed metadata and batched ROM writes

The v5 writer borrows mapping vectors, symbol tables and symbol records
during encoding. The owned snapshot API remains available. Emission
reserves mapping space from the plan length. Encoder buffers use the
in-memory sizes as initial estimates and can grow. With metadata enabled,
Rayon splits Stargate's 12 main ROMs into two batches alongside the
encoders. Repeated paths stay sequential. Metadata publication still
waits for successful ROM writes.

Release binaries, default Rayon, no persistent AST cache, warm filesystem.
CLI medians include 100 fresh processes per command and binary, including
writes for builds. Stargate main-target phase medians use 80 separate
instrumented builds. Times are in ms. Encoding overlaps ROM writes, so
the phase savings cannot be added together.

| Measurement | Before | After |
| --- | ---: | ---: |
| Source snapshot | 0.0554 | 0.0017 |
| Metadata encoding | 0.349 | 0.218 |
| ROM writes | 0.633 | 0.502 |
| Total writing | 0.915 | 0.776 |
| Stargate check | 9.485 | 9.526 |
| Stargate build | 10.708 | 10.485 |
| T2K check | 9.828 | 9.879 |
| T2K build | 10.104 | 10.118 |

Stargate builds saved about 0.22 ms. The checks and T2K builds showed
little change. The reader matched both Stargate targets across 21,274
mappings, 13,290 boundaries and 4,296 scoped symbol names and values.
Target info matched after sorting unordered collections. The single-file
regression test also compares both encoded payloads with the owned format.
All 13 ROMs and 117,210 available T2K bytes matched. The archive still
lacks 5,808 bytes.

### Reference ROM loading overlap experiment

Tested a single Rayon job reading each target's references in declaration
order alongside parsing or semantic analysis. The target thread registered
the results before emission. Neither schedule produced a repeatable
end-to-end improvement, so reference loading remains sequential.

Stargate release CLI medians in ms, default Rayon, fresh processes, warm
filesystem, persistent AST cache off. Each column pair comes from a
separate shuffled comparison. Builds include ROM and metadata writes.

| Schedule | Check (160 runs) | Build (160 runs) | Check (125 runs) | Build (125 runs) |
| --- | ---: | ---: | ---: | ---: |
| Existing | 9.775 | 10.692 | 9.779 | 10.732 |
| During parsing | 9.784 | 10.702 | 9.765 | 10.748 |
| During semantic analysis | 9.737 | 10.727 | 9.760 | 10.760 |
| During parsing, multiple ROMs only | 9.763 | 10.757 | — | — |
| No reference declarations (control) | — | — | 9.649 | 10.630 |

Separate 80-run instrumented checks measured 0.300 ms for the main
target's reference reads. Moving them alongside parsing increased
load_lex_parse from 1.874 to 2.115 ms. Even removing reference declarations
entirely saved only about 0.10 ms per build in the control. That control
also skips byte comparisons and changes configuration parsing, so it
doesn't measure isolated I/O cost. Checksums stayed enabled. All 13 output
ROMs matched the fixture at the start and end of each comparison.

### Local label and macro traversal

Assignment and reference scoping already use separate sparse lists.
Assignments must be registered before imports and forward references are
resolved. Local renaming now visits only file boundaries, global PC labels
and local definitions or references collected during the definitions pass.
Sorting these IDs restores file insertion order across nested includes.
Replacing the item directly also avoids cloning the original file node.

After detaching nested macros, collect loop index names once per definition.
Each invocation still creates its own bindings. This removes a body walk
per call, though the change to macro timing on Stargate was small.

Release medians in ms with automatic Rayon scheduling and no disk AST cache.
The main target phases cover 80 instrumented checks. CLI measurements use
160 shuffled fresh processes per Stargate case and 100 per T2K case.
Builds include writes.

| Measurement | Before | After |
| --- | ---: | ---: |
| Stargate local renaming | 0.214 | 0.114 |
| Stargate macro definitions | 0.208 | 0.204 |
| Stargate semantic analysis | 1.571 | 1.421 |
| Stargate check | 9.854 | 9.731 |
| Stargate build | 10.764 | 10.697 |
| T2K check | 9.862 | 9.883 |
| T2K build | 10.255 | 10.200 |

The semantic gain was clearer than the small CLI changes. Stargate matched
all 13 ROMs and both decoded metadata bundles across 21,274 mappings,
13,290 boundaries and 4,296 scoped names and values. T2K matched the
117,210 available bytes, excluding 5,808 missing from the source archive.

### Dense symbol insertion and resolved AST storage

Append a new symbol directly when its ID is next in an existing dense
scope and the sparse map is empty. Keep the general path for gaps,
replacements and sparse records. Estimate the number of resolved AST
values from the assignment, label and macro work lists. Reserving this
space preserves sharing of immutable file nodes until each replacement.
Trials changing root lookup, empty import checks and the lifetime of the
mutable symbol borrow gave no consistent improvement. Name hashing and
resolution rules are unchanged.

Release CLI medians in ms with automatic Rayon scheduling, warm filesystem
and no disk AST cache. Stargate combines two shuffled comparisons of 160
fresh processes per case. T2K uses 100. Builds include metadata and ROM
writes when configured. Main-target phases use 80 instrumented checks.

| Measurement | Before | After |
| --- | ---: | ---: |
| Stargate assignment scoping | 0.316 | 0.295 |
| Stargate label scoping | 0.441 | 0.382 |
| Stargate semantic analysis | 1.355 | 1.303 |
| Stargate check | 8.943 | 8.812 |
| Stargate build | 9.759 | 9.664 |
| T2K check | 9.312 | 9.226 |
| T2K build | 9.599 | 9.511 |

Stargate builds below 10 ms rose from 229 to 258 of 320. The new 90th
percentile was 10.43 ms. The baseline also ran faster than in earlier
sessions, so use the within-run comparison to estimate the saving.
Both Stargate targets matched the prior decoded metadata and all 13 ROMs.
The available 117,210 T2K reference bytes matched, with 5,808 missing
archive bytes excluded as before.

### Overlap CLI syntax teardown with file writes

Instrumenting field drops over 80 Stargate main-target runs measured
0.302 ms for check cleanup and 0.326 ms for build cleanup. Dropping the
assembly AST after the token cache released the shared file trees and
took 0.218 ms on builds. Distributing individual file drops across Rayon
did not improve checks.

A one-shot CLI build now releases the cached tokens and assembly AST on
one scoped worker while the target thread writes the outputs. Cleanup
finishes before returning, including on output errors. AST dumps, serial
parsing and one-worker pools use the original path. Checks and library
callers are unchanged. Testing the AST dump uncovered a pre-existing
Clap type mismatch in the asm subcommand. It now reads paths and numeric
arguments using their declared types.

Final release medians in ms with automatic Rayon scheduling, warm
filesystem, persistent AST cache off and fresh processes. Stargate used
160 shuffled runs per case and T2K used 100. Builds include output writes.

| Measurement | Before | After |
| --- | ---: | ---: |
| Stargate check | 9.039 | 9.039 |
| Stargate build | 9.989 | 9.657 |
| T2K check | 9.432 | 9.409 |
| T2K build | 9.642 | 9.500 |

In a separate comparison before the asm argument fix, Stargate build
medians went from 9.410 to 9.194 ms. Host load matters. In the final
comparison, 96 of 160 Stargate builds finished under 10 ms, up from 81.
Both decoded metadata bundles, all 13 Stargate ROMs and the available
117,210 T2K bytes matched. The archive lacks 5,808 bytes.

### Dropzone NMOS 6502

Use the external Dropzone-6502 fixture with main.gazm including game.gazm.
Run these commands from the fixture directory with the release binary on PATH.

```sh
gazm build
cmp rebuilt.bin expected.bin
GAZM="$(command -v gazm)" python3 bench.py 100
```

The 12,965-line game file contains multiline repeat blocks. Previously
a repeat caused the parallel streaming parser to abandon its work and
retry with full-file tokens. Each window now buffers complete repeat
blocks and counts braces in tokens. A split block still triggers a retry
so the full parser retains control of diagnostics and lookahead.

The 6502 build script generates all 256 opcode records and preferred
addressing-mode encodings from the documented table and NMOS extensions.
Three-byte mnemonic lookup handles ASCII case without allocating. The
parser dispatches on operand prefixes. Sizing still selects zero page or
absolute when both are possible, and emission uses that selection.
Choosing literal widths earlier showed little additional benefit.

Release CLI medians in ms with fresh processes, warm filesystem, default
Rayon and no AST disk cache. Dropzone used 160 shuffled runs per command
and executable. Stargate and T2K used 100. Separate instrumented Dropzone
builds used 80 runs, or 45 with --no-async.

| Measurement | Before | After |
| --- | ---: | ---: |
| Dropzone check | 7.610 | 6.445 |
| Dropzone build | 7.660 | 6.494 |
| Dropzone load, lex and parse | 3.304 | 1.996 |
| Dropzone serial load, lex and parse | 4.113 | 3.046 |
| Dropzone semantic analysis | 0.626 | 0.704 |
| Dropzone sizing | 0.340 | 0.367 |
| Dropzone emission | 0.593 | 0.581 |
| Stargate check | 8.942 | 9.005 |
| Stargate build | 9.620 | 9.642 |
| T2K check | 9.612 | 9.536 |
| T2K build | 9.679 | 9.745 |

Every Dropzone build matched 46,816 bytes at $0820 through $BEFF.
The fixture's separate bench.py run deletes the output before each build
and measured 7.419 ms across 100 verified builds. The optional 6502 AST
cache reused both files. In a separate 75-run comparison warm hits changed
check from 6.276 to 5.954 ms and build from 6.377 to 6.227 ms.
All 13 Stargate ROMs matched, as did 117,210 available T2K bytes. The
archive still lacks 5,808 bytes. Changes on those two workloads were
within normal variation.

## Z80 build performance on Pac-Man

The local fixture has a 16,384-byte reference and two layouts of the same
program. The single listing uses two source files including its entry point.
The modular build uses 19 modules, an include list and an entry point.
Use a disposable project copy because both configurations write the same
combined binary and four chip images.

```sh
gazm build
cmp maincpu.bin rebuilt.bin
gazm build modular.toml
cmp maincpu.bin rebuilt.bin
```

Baseline Gazm `9d834a5` with sibling crates `764bbbf`. Both revisions used
Cargo release builds and Rayon's default worker count. Each case ran in a
fresh process with four warmups and 80 measured builds in shuffled order.
The table reports median wall time in milliseconds with p90 in parentheses.
It includes startup and writes. The harness removed the combined output
before timing and checked both the combined bytes and concatenated chip
images after timing each run. The OS file cache was warm.

| Layout | Baseline | Generated tables | Generated tables with warm `--ast-cache` |
| --- | ---: | ---: | ---: |
| Single listing | 27.81 (29.97) | 4.97 (5.32) | 4.25 (4.55) |
| Modular | 14.32 (15.82) | 4.65 (5.05) | 4.42 (4.74) |

A separate 30-run sample using `--timings` put median `load_lex_parse` at
24.24 → 1.75 ms for the single listing and 10.93 → 1.15 ms for modular
assembly with disk caching disabled. Sizing and emission together stayed
near 0.3 ms. The main saving came from compiling the operand templates once
and removing per-instruction sorting, splitting and string allocation.
