# Gazm 0.13.0

This release adds expression functions, dependency-aware builds, a project-local IR cache and routine profiling for the 6809 and 6800. The offline manual and source analysis API support editors and assembly tooling.

## Migrating from 0.12.2

- Add `.gazm/` to `.gitignore`. Builds and checks share `.gazm/ir-v1/` beside the configuration. Use `--no-cache` when cache contents are untrusted or when repeatedly editing a single large file. Delete the cache directory to start fresh.
- Put `requires-gazm = "0.13.0"` above the first TOML table in projects that adopt the new syntax. Existing projects can keep their current minimum.
- Rebuild the editor grammar for function highlighting and restart the language server. Run `gazm docs build --out manual` to export the reference matching the new executable.
- Run `gazm build` before checking a project that needs generated inputs. Each consumer waits for its declared producers. A check reads existing files and leaves project outputs untouched.

## Faster assembly

Gazm parses each file directly into an immutable indexed tree. Repeated
includes share syntax while keeping their own scopes and edits. The parser
emits postfix expressions, and the assembly IR handles layout and emission on all six backends. Indexed scope searches and interned labels reduce repeated work.

Checks and builds without metadata skip the address-to-source map. Data
directives now produce one mapping per emission, fixing reversed logical
and physical addresses in debugger lookups after `put`. Rebuild existing
metadata bundles to pick up the correction.

Independent targets share the Rayon worker pool. Diagnostics and timing rows stay in configuration order. Give
concurrent targets distinct output paths.

Gazm now uses generated Z80 instruction tables for parsing, sizing and
emission. Repeated `EX AF,AF'` instructions assemble correctly. Indexed
operands such as `LD A,(IX)` use a zero displacement, and `OUT0 (n),r`
now accepts the register after the port.

Set `GAZM_CACHE_DIR` to an absolute path to override the IR cache root.
Use `--file-ir` for in-memory file lowering. The older `--ast-cache` option
selects the separate parsed-tree cache for trusted projects.
See [IR measurements](FILE_IR.md) and [T2K cache comparisons](T2K_AST_CACHE.md).

## Write and test assembly

- Run `gazm explain lda --cpu 6809` or `gazm explain ldaa --cpu 6800` for
  CPU-specific flags, examples, addressing modes and timings. The same
  offline help supports editor hover. Use `;;;` comments to document labels.
- Run `gazm test` to execute isolated 6800 and 6809 routine tests. Seed
  pointers with `set word`, trace instructions, check memory writes and
  request JSON results. See the [test guide](../gazm/assets/guides/testing.md).
- Run `gazm test draw --profile` to rank instructions by total cycles for
  each matching test. Add `--json` for every executed address. Enforce a
  budget with `assert cycles <= 640` after the call.
- Set `profile-test = "draw"` under `[lsp]` in `gazm.toml` to run one
  named routine test after successful editor assembly. Opcode hovers show
  measured costs. Diagnostics flag failed tests and suggest addressing,
  branch or register changes to check. Measurements apply to that input
  in the isolated CPU emulator and exclude hardware contention.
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

## Rust API changes

For Rust consumers,
review explicit `Opts` initialisers for the new `launch_dir`, `skip_lookup`,
`skip_source_map`, `ast_cache`, `file_ir`, `ir_cache` and `depends_on` fields. The library still builds the editor index by default.
Code that worked directly with the previous tree representation should use
the indexed AST API. Source builds need the matching sibling crates.

Rust callers using the sizing pass directly now receive an `AssemblyPlan`.
Pass it by reference to `compile` with the same AST. Use `plan.entries()` to
inspect the statements or `plan.iter()` for each entry and its optional
replacement kind. When the replacement is absent, read the original kind
from the AST using `entry.node_id`. This replaces `PlanEntry::kind`. Loop
bindings now use `ThinVec`.

The persistent check worker remains an experiment. This release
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

Use `Assembler::assemble_with_facts(opts)` for scoped symbol sites, include
and macro origins, and emitted byte ranges. See the [metadata contract](METADATA_CONTRACT.md).
The saved metadata format is unchanged. The matching sibling crates revision
used for local verification is `bae8609`.

See [release measurements](BENCHMARKS_0.13.0.md) for cold builds, warm builds and single-file edits.
