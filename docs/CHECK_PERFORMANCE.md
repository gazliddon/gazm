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
