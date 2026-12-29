# T2K AST cache experiment

Keep the default [IR cache](FILE_IR.md) for T2K. Avoid `--ast-cache`. Reading all 48 cached trees
consistently took longer than parsing the files. Other projects can opt
in to caching 68000 and Jaguar RISC files with `--ast-cache`.

## Release results

Median wall time in milliseconds, including process startup and shutdown.
Each case ran 80 times after five warmups with shuffled order and default
Rayon settings. The OS file cache was warm. Empty means the project AST
cache was removed before each timed invocation. A build includes writing
all 14 outputs. Checks do not write the binaries.

| Project cache state | Hits | Build | Build p90 | Check | Check p90 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Disabled | 0 | 11.24 | 11.73 | 11.23 | 11.80 |
| Empty | 0 | 14.31 | 15.27 | 14.07 | 15.20 |
| Warm | 48 | 12.49 | 12.89 | 12.52 | 12.90 |
| Edit main.s (68000) | 47 | 12.77 | 13.27 | 12.83 | 13.19 |
| Edit antelope.s (JRISC) | 47 | 12.51 | 13.03 | 12.49 | 13.13 |

The two edit cases replaced a trailing comment before each timed run in
separate working copies. Cache entries are per source path and target.
An initial check populated the cache for a subsequent build.

## Why it happens

The disk cache held 4,048,678 bytes. The largest record alone was
2,175,963 bytes. The 359,969-byte main.s can be parsed in parallel
windows. Reconstructing a cached tree reads a sequence of node records
and then links their edges serially within the file. Separate timing runs
showed median `load_lex_parse` for the main target rising from 3.22 to
4.41 ms. For the smaller JRISC antelope target it fell from 1.24 to 1.07 ms.

In a second experiment a scratch executable bypassed caching for 68000
files eligible for parallel parsing (128 KiB or larger, multiple workers).
That left 47 cache hits. Median builds took 11.30 ms with caching disabled,
11.25 ms with selective caching and 12.50 ms with full caching. This
removed the slowdown but gave little advantage over leaving the cache off.
The size rule was not added to Gazm. A future file-local IR cache should
benchmark parallel decoding and binding on this same large source.

## Validation

All timed builds reproduced the 14 reference outputs. The separate ROM
comparison covered 117,210 bytes across three 68000 and nine JRISC targets.
The archive lacks DIGITS.S and OBJ2D.DAT, excluding 5,808 bytes. Warm
and uncached builds agreed on 6,964 symbols and 22,714 instruction
boundaries. The workspace passed 259 tests and the Gazm differential
configuration passed 242 tests.

## Repeating the comparison

Use a disposable T2K project with an empty project cache and the same
release executable for all commands.

```sh
gazm build
gazm check --ast-cache
gazm build --ast-cache --timings warm.jsonl
```

Sum `ast_cache_hits` over the 12 target records in the last invocation.
Time separate runs without timing logs. JRISC expands text macros again
when validating source ranges on a cache hit. Its cached operation stores
a table row so GPU and DSP instructions sharing a numeric opcode remain
distinct. Invalid table rows cause Gazm to reparse the file.
