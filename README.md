# Gazm

Gazm assembles 6809, 6800, 6502, Z80, 68000 and Jaguar RISC source. It includes a Rust library, a command-line assembler, offline reference material and a Neovim plugin.

See the [0.13.0 release notes](docs/RELEASE_NOTES_0.13.0.md) for changes since v0.12.2 and upgrade guidance.

The project is a Cargo workspace:

| Package | Purpose |
| --- | --- |
| `gazm` | Assembler library and `gazm` CLI |
| `gazm-ir` | Assembly expressions, layout and emission |
| `gazm-metadata` | Reader for debugger metadata |
| `makehelp` | Build-time generator for embedded help text |
| `gazm-plugin` | Neovim Lua integration and Tree-sitter grammar |

## Prerequisites

Use the stable Rust toolchain declared in `rust-toolchain.toml`. The `gazm` crate also expects sibling workspace crates in `../crates` (`emu6800`, `emu6809`, `grl-sources`, `grl-eval`, and `unraveler`). This repository is normally checked out beside those crates.

## Build and test

From the repository root:

```sh
cargo build -p gazm
cargo test -p gazm
cargo test --workspace
```

For a fast syntax/type check, use `cargo check -p gazm`. Formatting is checked with `cargo fmt --all -- --check`.

## Create a game project

```sh
gazm new --list
gazm new --list
gazm new demo wms/stargate
cd demo
gazm build
mame stargate -rompath roms -window
```

The binary includes compressed, editable projects. Give it a new directory name and a family/machine identifier. Existing directories are left untouched. The [Stargate example](gazm/assets/examples/wms/stargate/README.md) is a silent homebrew game with a joystick test, hardware notes and an agent guide. In a trusted checkout run `gazm test --machine` in the project with MAME installed to test it headlessly.

For the Robotron hardware template use `gazm new demo2 wms/robotron`. See the [SC1 example](gazm/assets/examples/wms/robotron/README.md) and the [Stargate raster demo](gazm/assets/examples/wms/stargate/docs/raster.md).

Add machines under `gazm/assets/examples/<family>/<machine>/` with a buildable `gazm.toml` including a project name. The build packages root Markdown files, `.gitignore` and text files under `src/`, `docs/` and `tests/`. Run `cargo test -p gazm --test new` to extract and assemble every example.

## Offline help and tests

Edit opcode help in `gazm/assets/help/6800/<mnemonic>.md` or `gazm/assets/help/6809/<mnemonic>.md`. Use lowercase filenames and a fenced `asm` example. Each processor has its own page even when mnemonics match. Shared diagnostics live directly in `gazm/assets/help/`. Rebuild Gazm to update both editor hovers and command-line help.

From a project directory run `gazm explain --list`, `gazm explain --search register` or `gazm explain lda --cpu 6809`. Put `;;;` lines above labels to document routines for hover and `gazm explain`. Project guides live in `docs/*.md`. Multi-target projects default to the target named main. Use `--target` to select another.

Run `gazm test` to assemble once and execute isolated 6809 or 6800 [test blocks](gazm/assets/guides/testing.md). Use `gazm test paddle --profile` to rank instructions by total cycles, `gazm test paddle --trace` for execution order or `gazm test --failed --json` for machine-readable failures. Only `--machine` runs the project's shell script. Review it before running it.

## CLI quick start

Gazm's config-driven commands read `gazm.toml` (or a path supplied as the first argument):

```sh
cargo run -p gazm -- check path/to/gazm.toml
cargo run -p gazm -- build path/to/gazm.toml
```

### Reusing file IR

Gazm automatically shares file IR between `gazm check` and `gazm build`
for 6502, 6800, 6809, Z80, 68000 and JRISC targets. Run `gazm -v build`
to see disk hits. The first run fills `.gazm/ir-v1/` beside the config file.
Keep `.gazm/` in `.gitignore`. Use `--no-cache` if the checkout contains
cache files you do not trust. Set `GAZM_CACHE_DIR` to an absolute path
to override the IR cache root.

Use `--no-cache` to skip cache reads and writes. This can help when editing
one large file repeatedly. See [file IR and measurements](docs/FILE_IR.md).

### Reusing parsed files

On trusted 6502, 6800, 6809, Z80, 68000 and JRISC projects, opt in per invocation. Both commands
share the same cache. The first run pays the cost of saving parsed files.

```sh
gazm check --ast-cache -v
gazm build --ast-cache -v
```

Gazm reads each source and checks its resolved path, content hash, CPU,
variables, parser settings and Gazm executable stamp. A hit skips lexing
and parsing that file. Include discovery, symbol resolution, sizing,
emission and binary checks still run. Only `build` writes project outputs.
The verbose report shows disk hits separately from in-memory token reuse.
JSONL timing records include `ast_cache_hits`. See the
[Stargate](docs/CHECK_PERFORMANCE.md) and [T2K](docs/T2K_AST_CACHE.md)
comparisons for cold, warm and edited-file measurements. Large files can
parse faster in parallel than they decode from disk.

The cache stores one revision per source path and target name under
`.gazm/ast-v1/` beside the config file. Entries for renamed or deleted
files can remain until you delete this directory. Keep it out of version
control. Checksums detect accidental damage but do not authenticate files.
Omit the flag to bypass the cache. Missing, damaged or unwritable entries
fall back to ordinary parsing.

The direct `asm` command is useful for one-off files:

```sh
cargo run -p gazm -- asm path/to/program.gazm --mem-size 65536 --max-errors 10
```

Global flags include `-v`/`--verbose`, `--verbose-errors`, and `--no-async`. Use `gazm fmt --help` for in-place formatting and `gazm lsp --help` for language server options.

A minimal config looks like:

```toml
[opts]
project-file = "program.gazm"
cpu = "Cpu6809"
mem-size = 65536
metadata = "program.meta"
```

The config directory sets the project root. Source lookup checks the launch directory first, then the configured search paths. See `gazm/assets/gazm.toml` for a checked-in example and `gazm/src/opts.rs` for the complete option model.

## Frontend profiling

Build from the workspace root with `cargo build --release -p gazm --features frontend-profile`.
Run that binary from the assembly project with `-v build --timings frontend.jsonl`.
The feature adds a verbose breakdown and a `frontend` array to each JSONL target record.
Default builds omit the probes. Use `--no-async` after `build` for a serial comparison.

Each nonempty include batch records wall time and its files in discovery order.
File start and end times are offsets from the batch start. All `_ns` fields use
nanoseconds. Compare end times to see which file delayed the next batch.
Summed file durations overlap under Rayon and include waits. Use
`phases_ms.load_lex_parse` for elapsed time. Reads include byte-cache lookups and
may hit the OS cache. Editor snapshots skip source preparation. Parsing includes
AST creation and name interning, with counts for node additions (including
rolled-back work) and intern calls. File setup and scheduling can leave gaps
between the measured steps. Timing logs include source paths.

## Source and output flow

The frontend parses each file into an immutable indexed tree. The semantic layer creates a separate view for each include occurrence. Sizing produces a linear plan that emission replays. Both `check` and `build` emit bytes in memory. Only `build` writes configured project outputs, including ROMs and optional metadata.

More detail is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Contributor and AI-agent workflow guidance is in [AGENTS.md](AGENTS.md).
Current priorities, repository boundaries, and Stargate validation steps are in [docs/PROJECT_STATUS.md](docs/PROJECT_STATUS.md).

### Expression functions, binary inputs and mixed-CPU builds

Use `fn spr_row(sprite, row) = sprite + row * 3` for a calculation that returns
a number during assembly. A `;;;` comment above the declaration appears in
editor help and `gazm explain spr_row --json`. Use `filesize("gpu.bin")` to
query the current byte count. A consuming target can declare
`depends-on = ["gpu"]` in its `[[targets]]` table. Build once before checking
a clean project that reads generated binaries. Checks never write them.

Run `gazm explain functions`, `gazm explain filesize` or
`gazm explain depends-on` for tested examples. Use `gazm docs build --out manual`
for an offline HTML reference, Markdown manual and versioned JSON catalogue.
This export contains built-in topics only. Detailed opcode pages currently
cover the 6809 and 6800. Other CPU selections identify the coverage gap.
