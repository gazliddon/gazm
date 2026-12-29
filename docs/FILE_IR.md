# File-local IR in Gazm

Gazm automatically caches file IR for 6502, 6800, 6809, Z80, 68000 and
JRISC builds and checks. A check can warm the next build.

```sh
gazm check
gazm -v build --timings build.jsonl
gazm build --no-cache
```

Use `--no-cache` (alias `--no-ir-cache`) for the original project-wide
lowering path. Use `--file-ir` for in-memory file lowering or `--ast-cache`
for the separate project-local syntax cache on trusted projects.
Explicit `--ir-cache` still requests file IR and reports incompatible modes.
The library and language server retain their existing defaults.

## What each worker produces

1. Read a file, check its identity and try its entry. On a miss, parse and
   lower CPU instructions, data expressions, reserves, origins, fills and
   memory copies. Large inputs can use the existing streaming or token
   batches. Each worker lowers its batch before the source-ordered merge.
2. Store operation descriptors and postfix operands in two dense arrays.
   The indexed tree retains source anchors, unresolved name uses,
   declarations, include requests, control flow and macro bodies. Operand
   subtrees that were folded into the arrays are removed. Expressions such
   as `sizeof` that need later context stay with the ordinary binder.
   Folded node counts preserve the numbering of generated macro scopes.
3. Give every inclusion its own links and bindings while sharing the
   immutable arrays. An input in a postfix expression consumes the next
   name use in the current instance. Bind against the current scope,
   equates, macro arguments and loop indices. Read binary includes from
   the current inputs. Finish address selection, layout and emission
   in the existing target pipeline.

This is a hybrid representation. The indexed portion still drives semantic
analysis and source mapping. The cached records contain neither final
addresses nor a reusable machine-code image. Legacy assembly, simultaneous
legacy verification, editor lookup and AST dumps require the full syntax
path. The CPU encoders are shared by all IR modes.

## Storage and recovery

Gazm keeps one revision per resolved source path and target name under
`.gazm/ir-v1/` beside the project configuration, regardless of the working
directory. Keep `.gazm/` in `.gitignore`. Delete `.gazm/ir-v1/` to start
fresh. Use `--no-cache` if you do not trust existing cache files.
Set `GAZM_CACHE_DIR` to an absolute path to store IR under its `ir-v1/`
subdirectory instead. Relative overrides disable persistence.

Identity includes source contents, CPU,
dialect, variables, parser options and the executable stamp. JRISC positions
are validated against macro-expanded text. Missing, stale or damaged entries
are rebuilt. Publication uses a temporary file and rename. An unwritable
cache can still assemble. The checksum detects accidental damage and offers
no authentication. Keep the directory local and out of version control.

On a hit, the operation arrays and indexed records can decode concurrently.
Large record streams contain offsets every 2,048 nodes. Rayon workers
decode disjoint ranges, then Gazm restores and checks links in source order.
`--no-async` uses the same serialized layout with serial decoding.

Verbose output reports disk IR hits. The JSONL field `ir_cache_hits` is
separate from `ast_cache_hits` and in-memory token reuse. File work falls
under `load_lex_parse`. Project binding and remaining lowering contribute
to `ir_lower`. Compare whole-process times since work moved between stages.

## Default cache measurements

Median release build times in milliseconds including startup, writes and
shutdown, with five warmups, shuffled order and default Rayon settings.
Each binary was checked after every run. The first four columns use 60
runs each with unchanged sources. Empty means a new IR directory with
warm OS file caches. The last two use 35 runs with a comment changed in
the file named in the editing study below. Off means `--no-cache`.

| Project | Old default | Off | Empty | Warm default | Edit off | Edit default |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Stargate with sound | 9.56 | 9.59 | 10.28 | 8.63 | 9.26 | 8.47 |
| Dropzone | 6.13 | 6.10 | 7.21 | 5.64 | 6.33 | 7.20 |
| Pac-Man single | 4.89 | 4.86 | 5.56 | 3.99 | 4.91 | 5.35 |
| Pac-Man modular | 4.55 | 4.45 | 5.51 | 4.25 | 4.62 | 4.51 |
| T2K | 10.17 | 10.17 | 12.57 | 9.09 | 10.04 | 11.16 |

A separate T2K check with an empty cache primed all 48 entries for a
subsequent build across 12 targets. Large edits can cost more than a
fresh parse because Gazm also replaces the changed entry.

## Earlier release study before the default changed

Each value is a median in milliseconds from a fresh CLI process through
exit, including binary writes. Each case had five warmups and 80 measured
runs in shuffled order with default Rayon settings and warm OS file caches.
The previous binary included Jaguar AST cache support. The normal column
corresponds to today’s `--no-cache`. File IR means `--file-ir`. Empty IR
includes writing the cache from scratch. Warm columns use unchanged sources.

| Project | Previous | Normal | File IR | Empty IR | Warm AST | Warm IR |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Stargate including sound | 9.73 | 9.64 | 9.79 | 10.52 | 8.95 | 8.92 |
| Dropzone | 6.46 | 6.48 | 6.64 | 7.64 | 6.39 | 6.04 |
| Pac-Man single | 5.03 | 4.94 | 5.11 | 5.72 | 4.21 | 4.06 |
| Pac-Man modular | 4.83 | 4.85 | 4.92 | 5.95 | 4.55 | 4.54 |
| T2K | 10.29 | 10.39 | 10.25 | 12.93 | 11.70 | 9.35 |

A 60-run repeat put T2K at 10.30 ms previously, 10.29 ms normally and
9.22 ms with warm IR. Differences near a tenth of a millisecond should
be treated cautiously. The uncached file path has no consistent advantage.
The existing AST cache remains competitive on Stargate and modular Pac-Man.

## Editing one file

For 40 rounds, change a trailing comment outside the timed interval so that
one source entry misses in each cache. All outputs should remain identical.

| Project | Edited source | Normal | AST cache | IR cache |
| --- | --- | ---: | ---: | ---: |
| Stargate | terrain.gazm | 9.37 | 8.78 | 8.73 |
| Dropzone | game.gazm | 6.35 | 7.11 | 7.29 |
| Pac-Man single | game.gazm | 4.84 | 5.33 | 5.39 |
| Pac-Man modular | timers_and_inputs.gazm | 4.59 | 4.47 | 4.45 |
| T2K | main.s | 10.34 | 11.83 | 11.51 |

All timed builds recreated and compared the expected binaries. All 48 T2K
entries were reused on a warm build. The 12 targets agreed on 6,964 symbols
and 22,714 instruction boundaries. Independent ROM validation covered
117,210 bytes. The archive lacks DIGITS.S and OBJ2D.DAT, excluding 5,808
bytes. Tests also cover repeated inclusion under different scopes,
caller equate and macro changes, binary input changes, damaged entries,
and a 5,000-statement source crossing multiple chunk boundaries.

## Lessons for a larger language

- The key design decision is which facts a worker may assume about other
  files. Preserve unresolved uses until the importing context is known.
  A typed cache would also need to track the imported interfaces and
  compile-time computations that influenced type checking.
- Cache granularity matters for edits. If one file dominates, measure
  per-declaration invalidation before investing in faster whole-file writes.
- Keep parallel work possible on hits and misses. The first prototype
  lowered each large file serially after parallel parsing. Moving that
  work to the parser jobs removed most of the T2K penalty. Splitting large
  cache reads also mattered. Source order still determines the result.
- Measure cold, unchanged and edited builds separately. A high hit count
  alone tells little about latency when the one miss is the largest input.

## Follow-up

Evaluate a build fingerprint and optional host-specific namespace for
accidental cross-machine cache reuse. Consider authenticated cache entries
separately for deliberate tampering. Keep ordinary cache files project-local.
