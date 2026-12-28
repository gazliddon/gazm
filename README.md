# Gazm

Gazm is a Rust-based assembler for Motorola 6800-family source, currently targeting 6809 and 6800 programs. It provides a reusable assembler library, a command-line interface, generated opcode/help documentation, and an editor plugin with Tree-sitter support.

The project is a Cargo workspace:

| Package | Purpose |
| --- | --- |
| `gazm` | Assembler library and `gazm` CLI |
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
gazm new demo wms/stargate
cd demo
gazm build
mame stargate -rompath roms -window
```

The binary includes compressed, editable projects. Give it a new directory name and a family/machine identifier. Existing directories are left untouched. The [Stargate example](gazm/assets/examples/wms/stargate/README.md) is a silent homebrew game with a joystick test, hardware notes and an agent guide. In a trusted checkout run `gazm test --machine` in the project with MAME installed to test it headlessly.

Add machines under `gazm/assets/examples/<family>/<machine>/` with a buildable `gazm.toml` including a project name. The build packages root Markdown files, `.gitignore` and text files under `src/`, `docs/` and `tests/`. Run `cargo test -p gazm --test new` to extract and assemble every example.

## Offline help and tests

Edit opcode help in `gazm/assets/help/6800/<mnemonic>.md` or `gazm/assets/help/6809/<mnemonic>.md`. Use lowercase filenames and a fenced `asm` example. Each processor has its own page even when mnemonics match. Shared diagnostics live directly in `gazm/assets/help/`. Rebuild Gazm to update both editor hovers and command-line help.

From a project directory run `gazm explain --list`, `gazm explain --search register` or `gazm explain lda --cpu 6809`. Put `;;;` lines above labels to document routines for hover and `gazm explain`. Project guides live in `docs/*.md`. Multi-target projects default to the target named main. Use `--target` to select another.

Run `gazm test` to assemble once and execute isolated 6809 or 6800 [test blocks](gazm/assets/guides/testing.md). Use `gazm test paddle --trace` for instruction costs or `gazm test --failed --json` for machine-readable failures. Only `--machine` runs the project's shell script. Review it before running it.

## CLI quick start

Gazm's config-driven commands read `gazm.toml` (or a path supplied as the first argument):

```sh
cargo run -p gazm -- check path/to/gazm.toml
cargo run -p gazm -- build path/to/gazm.toml
```

### Reusing parsed files

On trusted 6800 and 6809 projects, opt in per invocation. Both commands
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
JSONL timing records include `ast_cache_hits`.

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

Global flags include `-v`/`--verbose`, `--verbose-errors`, and `--no-async`. Other subcommands are `test`, `fmt` (currently a placeholder), and `lsp` (currently a placeholder in the binary).

A minimal config looks like:

```toml
[opts]
project-file = "program.gazm"
cpu = "Cpu6809"
mem-size = 65536
source-mapping = "program.map"
syms-file = "program.sym"
```

Paths are interpreted relative to the config file directory. See `gazm/assets/gazm.toml` for a checked-in example and `gazm/src/opts.rs` for the complete option model.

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

The frontend tokenizes source and recursively discovers `include` files. The semantic layer expands those includes and builds the AST. The assembler resolves scopes/symbols, sizes instructions, compiles bytes, and writes configured outputs such as binaries, maps, symbols, dependency files, and AST/listing artifacts. CPU-specific parsing and instruction encoding live under `gazm/src/cpu6800` and `gazm/src/cpu6809`.

More detail is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Contributor and AI-agent workflow guidance is in [AGENTS.md](AGENTS.md).
Current priorities, repository boundaries, and Stargate validation steps are in [docs/PROJECT_STATUS.md](docs/PROJECT_STATUS.md).

## Current status

6800 and 6809 assembly paths are present and actively evolving. 6502, 65C02, and Z80 are represented in the CPU enum but are not implemented. The `fmt` and `lsp` CLI branches currently report TODO behavior. Historical release notes and open design work remain in `gazm/README.md`, `todo.md`, and `gazm/tood.md`.
