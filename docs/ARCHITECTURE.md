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
  The root runs first. Within each batch of discovered includes, Gazm
  prioritises large files if a later file exceeds both twice the average
  size of the first worker-sized group and the total bytes per worker.
  Sizes come from the path lookup or an editor snapshot. Rayon receives
  these jobs largest first. File IDs, results, diagnostics and nested
  discovery retain source order. Serial parsing bypasses scheduling.
- For files of at least 128 KiB, `frontend/batches.rs` first tries streaming
  lexing and parsing. It rounds 12 KiB job budgets to whole lines and caps
  the job count at twice the Rayon worker count. Each worker reads a token
  iterator from `LexWindow`, reuses one line buffer and commits statements to
  its own arena. The next token anchors empty spans, including at job
  boundaries. Unraveler can still backtrack within the buffered line.
  The finished trees are joined in source order. Later passes retain the AST.
  A possible multiline directive, ambiguous quote, lexer error or parse
  failure discards the attempt and retries with the full token document.
- On that fallback, `frontend/lexer.rs` can still lex whole-line ranges in
  parallel, budgeting one job per 32 KiB up to the worker count. Each job
  masks column-one comments and records file-relative positions. A lexer
  error or standalone apostrophe triggers serial lexing of the entire file.
  Serial mode and single-worker pools bypass both parallel paths.
- `frontend/batches.rs` can split one large token stream after lexing. At
  16,384 tokens or more, it budgets one job per 8,192 tokens up to the Rayon
  worker count. Cuts move to line breaks outside brace blocks. Each job
  has a private parse arena and reads the original token document, including
  lookahead beyond its end. If a statement crosses a cut or parsing fails,
  Gazm discards the batches and runs serial recovery on the same tokens.
  This preserves the diagnostic order, error limit and partial tree.
  Successful batches are joined in source order, rebasing links under one
  file root before include discovery. The cache still stores one tree per
  file. Serial mode, one worker and files with lexer errors bypass batching.
- `semantic/` builds an assembly view. Each occurrence has a contiguous range
  of IDs, independent links and a shared reference to its file tree. Each
  value slot initially references the file. The first semantic edit moves
  a copy into the view's local arena. A cursor follows occurrence links in
  source order. Insertion order keeps local label handling file-local.
  Ancestor checks reject cycles without rejecting repeated includes.
  The definition walk also records symbol uses and macro call sites.
  It visits macro bodies for scopes, documentation and local labels, then
  resumes recording top-level uses at the first node after each body.
  Call ordinals count only nodes that remain after detachment, preserving
  macro scope names. Targets without locals skip the renaming pass.
  Scope changes and loop declarations stay in order with
  label references. Imports resolve separately, and `sizeof` keeps the struct
  name for evaluation. The parser marks qualified paths as `TextScoped` and
  bare names as `Text`, so resolution can use the appropriate lookup directly.
- `assembler/`: the central `Assembler` type and its compilation pipeline.
  `binary.rs` models memory and output ranges; `scopes.rs` and `scopetracker.rs`
  handle symbol scope. `sizer.rs` walks the AST and records an `AssemblyPlan`
  in emission order. Each entry identifies an AST node, its scope, logical PC
  and any active loop bindings. Only statements that need a replacement
  encoding store a fixup in the plan's separate vector. Each visit has its
  own fixup because a loop can select different indexed widths for the same
  node. `compile.rs` replays the plan against the same AST and verifies the
  PC before each statement. `writers.rs` emits outputs.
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

Multi-target CLI builds and checks use one Rayon pool for assembly targets,
include parsing and metadata generation. Set `RAYON_NUM_THREADS` to bound
the shared worker count. With more targets than workers and at least two
workers, Gazm prioritises larger root files by byte length. Missing size
hints do not prevent normal path resolution or diagnostics.

Each target owns its assembler. A worker waiting on nested work can run
another target, so output and timing captures save and restore the outer
capture. The CLI reports results in configuration order. `--no-async`
selects a serial frontend within each target. Assign concurrent targets
distinct output files.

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

CLI builds and checks use `Assembler::assemble_once` for a fresh target. It
initialises output and reads each configured reference ROM once. Calling
`assemble` on an existing assembler still resets output, rereads references
and retains editor snapshots. Single-target commands run directly on the
calling thread and initialise Rayon only when parallel work is needed.

CLI builds and checks call `Opts::configure_batch` after selecting a target.
Both skip the editor index. Checks and builds without metadata also skip
the address-to-source map. Diagnostics use AST positions directly. Library
callers, LSP, `test` and `explain` retain both indexes by default. See [performance measurements](CHECK_PERFORMANCE.md).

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

## ROM and metadata output

For targets requesting metadata, one job writes the borrowed ROM chunks
in declaration order while the target encodes the source map and symbols
in parallel. The writer waits for the ROM results and runs checksum
reporting before writing the metadata file. A failed ROM write leaves
the previous metadata untouched. Other ROMs can already have changed.
The filesystem calls use ordinary writes without atomic replacement or
a forced flush to durable storage.

ROM-only targets can write distinct paths in parallel. Repeated identical
paths within a target force declaration order. This check compares path
values and does not detect aliases through symlinks or filesystem case
folding. Targets must avoid sharing output destinations.

The encoder writes each header and payload into its own vector, records
the lengths in the reserved fields, then appends the symbols to the source
vector. Readers see the same two consecutive versioned envelopes.

## Experimental assembly IR

See [Assembly IR](ASSEMBLY_IR.md) for the source-independent library, standalone and
differential builds for Z80, NMOS 6502, 6809, 6800, 68000 and JRISC,
measurements and remaining migration work.
