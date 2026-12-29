# Gazm allocation hints and disk caching

Keep the AST cache optional. Previous collection sizes help several large
allocations, but the measured build savings are small enough that a new
persistent file would need to justify its maintenance cost. Try reusing
workspace-local counts in long-lived processes first.

## How much previous sizes buy

These are fresh release CLI builds on one Mac, measured in milliseconds from
launch through process exit including output writes. Each column is the
median of 100 runs after five warmups. The three modes ran in shuffled
order in each round with the same instrumented executable, default Rayon
settings, AST cache off and a warm OS file cache. Gazm was at 0188723 and
its sibling crates at bae8609. The probes ran in disposable copies.

| Project | Existing reserves | Embedded hints | Disk hints | Hint bytes |
| --- | ---: | ---: | ---: | ---: |
| Stargate including sound | 9.492 | 9.237 | 9.313 | 1,080 |
| Dropzone | 6.048 | 5.889 | 5.951 | 528 |
| Pac-Man single | 4.693 | 4.597 | 4.667 | 276 |
| Pac-Man modular | 4.239 | 4.203 | 4.239 | 708 |
| T2K | 10.097 | 9.872 | 9.813 | 3,420 |

A recording pass collected lengths on unchanged inputs. The embedded mode
used a compiled table. Disk mode read a sorted table of 64-bit keys and
32-bit counts once per process. Both modes looked up the same data.
The experiment excludes publishing, validating and updating a production
cache. The small reversals between disk and embedded results illustrate
timing variation. In a second 80-run comparison the observed disk savings
against the instrumented baseline were 0.120, 0.170, -0.038, 0.014 and
0.149 ms respectively in table order.

Each timed build recreated and compared the reference outputs. These
covered 13 Stargate ROMs, Dropzone's rebuilt image, both Pac-Man combined
images and all 14 T2K outputs against prior builds. The independent T2K
ROM comparison covers 117,210 bytes, excluding 5,808 bytes for DIGITS.S
and OBJ2D.DAT missing from the archive.

## Where the growth happens

A separate allocator run recorded growing reallocations process-wide.
Each cell gives the median over seven measured runs. The byte columns
sum the old allocation sizes for growing reallocations whose returned
pointer changed. This measures storage affected by moves. Page remapping
can avoid physical copies. Hash tables that allocate a new buffer and
rehash entries internally escape this counter.

| Project | Growth calls before | With hints | Old bytes moved before | With hints |
| --- | ---: | ---: | ---: | ---: |
| Stargate | 1,250 | 1,130 | 3,705,996 | 1,382,140 |
| Dropzone | 340 | 284 | 334,235 | 115,851 |
| Pac-Man single | 182 | 148 | 145,236 | 70,324 |
| Pac-Man modular | 447 | 411 | 432,120 | 110,864 |
| T2K | 2,129 | 1,734 | 4,886,341 | 1,924,778 |

- Source indexing already counts line breaks before allocating. The
  frontend reserves tokens from bytes and line counts. The probe used
  file and range counts for tokens and serial, batched and streaming AST
  arenas. T2K grew four token buffers and three streaming arenas. Stargate
  used 39,927 of 73,208 initial AST slots across the two targets.
- Interning divides the prior total spelling count across 32 shards.
  Random hashing means per-shard occupancy still varies. The semantic
  probe covered scope, definition and use lists, local replacement storage
  and the dense root symbol row. It did not preallocate every nested scope.
- IR measurements covered statements, postfix terms, visits, frames and
  replacement instructions. The existing IR statement estimate avoided
  growth in all five cases. Stargate main used 20,064 visits after
  reserving 19,646, doubling capacity to 39,292.
- Source mappings already use the current visit count. The two Stargate
  metadata bundles and their symbol buffers fit the existing reserves.
  Other fixtures ran with their usual metadata settings.
- A separate 100-run test added 1/32 headroom to visits and reserved
  already-created dense symbol rows alongside name maps. Median changes
  ranged from a 0.001 ms slowdown to a 0.070 ms saving. No production
  reserve changes were made.

## When the syntax cache helps

The following independent runs used a regular release executable. Each
entry is the median elapsed time in ms with caching disabled / enabled.
Warm builds used 80 rounds. Edited builds and both check cases used 60.
Each comparison had five warmups. Checks do not write ROMs. Each edit
changed a trailing comment outside the timed interval, ensuring a fresh
file hash and identical assembled bytes.

| Project | Warm build | Edited build | Warm check | Edited check |
| --- | ---: | ---: | ---: | ---: |
| Stargate | 9.67 / 8.87 | 9.09 / 8.61 | 8.63 / 8.03 | 8.64 / 8.08 |
| Dropzone | 6.04 / 6.03 | 6.04 / 6.74 | 6.13 / 5.94 | 6.09 / 6.80 |
| Pac-Man single | 4.67 / 3.95 | 4.83 / 5.13 | 4.31 / 3.34 | 4.47 / 4.82 |
| Pac-Man modular | 4.26 / 4.05 | 4.32 / 4.25 | 4.02 / 3.78 | 4.37 / 4.36 |

The edits touched Stargate's terrain.gazm (21 KB), the two single-file
game.gazm listings (315 KB and 115 KB), and modular timers_and_inputs.gazm
(4 KB). This run predates [68000 and JRISC cache support](T2K_AST_CACHE.md).
A large edited file pays parsing and publication costs. Small edits can
leave most of a modular project reusable.

## Parallel lowering and a future IR cache

Gazm already runs target and file work on Rayon. A cache hit in the
current frontend restores a parsed tree before include resolution and
semantic analysis. Today's IR is produced after those steps. Its symbol
IDs, scoped operands, macro slots, source handles, resolved constants and
binary include data belong to that assembly.

1. Prototype one immutable file-local representation using the existing
   file jobs. Lower syntax, literal data, local expression terms and
   instruction candidates on a worker. Retain unresolved names, relative
   source positions, macro definitions and include requests. Emit no
   addresses or expanded loop visits. Keep a source-order index.
2. Bind the records at each include site in deterministic source order.
   Resolve caller scopes and macros, equates, local labels and file inputs.
   Preserve source chains for diagnostics, debugger mappings and editor
   lookups. Reuse a file twice under distinct scopes in tests.
3. Keep PC-dependent width selection and layout ordered per target.
   Apply parallelism across independent targets. A single large source
   can still use existing safe statement boundaries where available.
4. Measure parallel construction in memory before serializing anything.
   Compare decode plus binding with parsing plus lowering. Change a caller
   equate, macro, binary include and scope independently while keeping the
   included file unchanged. Compare bytes, diagnostics and metadata.
   Retire the CLI AST cache only if the new path covers those cases and
   pays for itself on warm builds and single-file edits.
