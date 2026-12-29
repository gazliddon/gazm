# Gazm 0.13.0 — draft release notes

Proposed minor release after v0.12.2. The assembler currently reports 0.12.2.

## Faster assembly

Gazm parses each file directly into an immutable indexed tree. Repeated
includes share syntax while keeping their own scopes and edits. The parser
emits postfix expressions, and sizing produces a plan that the binary writer
can replay. Indexed scope searches and interned labels reduce repeated work.

Checks and builds without metadata skip the address-to-source map. Data
directives now produce one mapping per emission, fixing reversed logical
and physical addresses in debugger lookups after `put`. Rebuild existing
metadata bundles to pick up the correction.

Multi-target checks and builds now start all targets before waiting for
results. Diagnostics and timing rows stay in configuration order. Give
concurrent targets distinct output paths.

Gazm now uses generated Z80 instruction tables for parsing, sizing and
emission. Repeated `EX AF,AF'` instructions assemble correctly. Indexed
operands such as `LD A,(IX)` use a zero displacement, and `OUT0 (n),r`
now accepts the register after the port.

For trusted 6502, 6800, 6809, Z80, 68000 and JRISC projects, try the optional persistent cache.

```sh
gazm check --ast-cache -v
gazm build --ast-cache -v
```

The first command populates `.gazm/ast-v1/`. The second can reuse the parsed
files. Gazm still reads source contents, resolves includes and symbols, sizes
instructions, emits bytes and checks references. Use `--no-cache` to skip both
caches. See the [Stargate](CHECK_PERFORMANCE.md) and [T2K](T2K_AST_CACHE.md) results.

By default, builds and checks share file IR in `.gazm/ir-v1/` beside the config.
Set `GAZM_CACHE_DIR` to override the location. Use `--file-ir` to run the
same lowering without persistence. See [file IR](FILE_IR.md) for trade-offs
on warm and edited builds.

## Write and test assembly

- Run `gazm explain lda --cpu 6809` or `gazm explain ldaa --cpu 6800` for
  CPU-specific flags, examples, addressing modes and timings. The same
  offline help supports editor hover. Use `;;;` comments to document labels.
- Run `gazm test` to execute isolated 6800 and 6809 routine tests. Seed
  pointers with `set word`, trace instructions, check memory writes and
  request JSON results. See the [test guide](../gazm/assets/guides/testing.md).
- Use `gazm test --machine` for frame-based scenarios with input, memory
  assertions and screenshots. Review the project's script before running it.
- The Neovim plugin uses native LSP registration and URI helpers.

## Start a Williams project

```sh
gazm new demo wms/stargate
gazm new demo2 wms/robotron
```

Both templates include assembly sources, hardware notes and tests. The
Stargate template also includes the Orbital Lights raster demo, cooperative
tasks, object pools and colour cycling. The Robotron template includes an
SC1 blitter library. List the built-in machines with `gazm new --list`.

## Upgrading

Existing CLI projects can leave the disk cache disabled. For Rust consumers,
review explicit `Opts` initialisers for the new `launch_dir`, `skip_lookup`,
`skip_source_map` and `ast_cache` fields. The library still builds the editor index by default.
Code that worked directly with the previous tree representation should use
the indexed AST API. Source builds need the matching sibling crates.

Rust callers using the sizing pass directly now receive an `AssemblyPlan`.
Pass it by reference to `compile` with the same AST. Use `plan.entries()` to
inspect the statements or `plan.iter()` for each entry and its optional
replacement kind. When the replacement is absent, read the original kind
from the AST using `entry.node_id`. This replaces `PlanEntry::kind`. Loop
bindings now use `ThinVec`.

The persistent check worker remains an experiment. This release proposal
does not install a background process or add a server command.

## Assembly expressions and generated inputs

- Define single-expression functions with `fn name(parameters) = expression`.
  Calls support lexical constants, nested calls, loop indices and forward
  labels. Function declarations and calls are available to the editor.
- Use `filesize("path")` and quoted macro arguments for binary packing.
  The unary operator `~` complements an integer.
- Declare `depends-on` on consumers in multi-target builds. The scheduler
  validates the graph and waits for successful producer writes. Checks
  still consume the current files on disk.
- Run `gazm docs build` to export the built-in reference offline. The
  example tests check emitted bytes against independent expectations.
