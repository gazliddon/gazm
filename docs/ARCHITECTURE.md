# Architecture

## Runtime Pipeline

```text
CLI / gazm.toml
        |
        v
    Opts + CPU selection
        |
        v
  Read source + index positions  ---> diagnostics
        |
        v
  Reuse or parse file AST + discover includes
        |
        v
  Shared file trees + assembly view
        |
        v
  Assembler (scopes, symbols, sizing, fixups)
        |
        v
  In-memory emission and checks, then optional output writers
```

`gazm/src/main.rs` owns process-level command dispatch. `gazm/src/cli/parse.rs`
maps Clap subcommands to `Opts`; `gazm/src/cli/config.rs` deserializes TOML and
makes the config directory the assembly working directory.

## Important Modules

- `frontend/`: common tokens, source locations, include tracking, and parser
  infrastructure.
- `cpu6800/`, `cpu6809/`: target-specific token and opcode parsing plus
  encoding/sizing rules.
- `frontend/tokenize.rs` coordinates source loading and parsing on Rayon
  workers or serially. The parser builds indexed nodes directly and emits
  postfix expressions. TokenStore retains one immutable indexed tree per file snapshot.
  Include paths are resolved for the current assembly. Dependency discovery
  schedules each resolved file once, even when several parents request it.
- `semantic/` builds an assembly view. Each occurrence has a contiguous range
  of IDs, independent links and a shared reference to its file tree. Each
  value slot initially references the file. The first semantic edit moves
  a copy into the view's local arena. A cursor follows occurrence links in
  source order. Insertion order keeps local label handling file-local.
  Ancestor checks reject cycles without rejecting repeated includes.
- `assembler/`: the central `Assembler` type and its compilation pipeline.
  `binary.rs` models memory and output ranges; `scopes.rs` and `scopetracker.rs`
  handle symbol scope; `sizer.rs` walks the AST once and produces a linear
  `plan.rs` walk plan (final node kinds with fixups applied, resolved scopes
  and PCs, loop-index bindings), which `compile.rs` replays to emit bytes;
  `writers.rs` emits outputs.
- `error.rs`: shared user-error and diagnostic collection. Preserve this path
  when adding diagnostics so CLI output remains consistent.
- `lsp/`: the language server runs project analysis on a worker and tracks
  document generations. Editor queries use the reference and definition index.
- `build.rs` + `makehelp/`: help Markdown is compiled into Rust in Cargo's
  `OUT_DIR` and included by `src/help/mod.rs`.

## Configuration and Paths

`gazm.toml` has optional `opts`, `vars`, `checksums`, and `lsp` tables. `opts`
is deserialized with kebab-case field names and rejects unknown fields. The
CLI captures the launch directory once. The config loader sets `assemble_dir`
to the config parent. Source lookup checks the launch directory before
the project and include search paths.

## Target scheduling and cache boundaries

The CLI starts all build or check targets before joining any of them.
Each owns an assembler and captures its diagnostics and timings. The CLI
reports them in configuration order. `--no-async` selects a serial frontend
within each target. Assign concurrent targets distinct output files.

`frontend/disk_cache.rs` is an optional second level after in-memory reuse.
The filename identifies the source path and target name. The entry checks
the source hash, path, CPU, compatibility mode, error limit, sorted variables
and executable stamp. The stamp includes version, size and modification time.
Each revision replaces the previous entry by renaming a temporary file.
Unsupported or uncacheable trees fall back to parsing. The cache is local
to trusted projects. Checksums detect accidental damage. Only reuse entries from trusted sources.

Preserve insertion order for local names and traversal order for sibling
links. Restore positions with the current source ID and rebind the root's
include parent. Never persist assembly views, resolved symbols or plans.
Bincode uses ordinal tags. Keep skipped variants last, and change the
`ast-v1` directory version when changing the cache format. Run the
`disk_cache` unit tests and `ast_cache` CLI integration test after changes.

Batch commands set `skip_lookup` to avoid building the editor index.
The symbol table remains available for assembly. Library callers, LSP and
`explain` retain the index by default. See [performance measurements](CHECK_PERFORMANCE.md).

## Extension Points

To add a CPU, update `cpukind.rs`, implement the CPU assembler/frontend modules,
and wire parsing/encoding without changing the shared assembler contracts. To
add an output, extend `Opts`, the assembler output state, and
`assembler/writers.rs`; add a fixture or focused test. To add help, create a
Markdown file under `gazm/assets/help/` and let `build.rs` regenerate the
embedded index.

## Language server and experimental worker

The editor language server and the experimental check worker have different
lifetimes and protocols. The latter was tested separately and is not a CLI
command. See the [experiment notes](CHECK_PERFORMANCE.md) for memory results.
