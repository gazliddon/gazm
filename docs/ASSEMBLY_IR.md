# Assembly IR experiment

## Why start here

The production sizer walks the semantic AST, binds labels, selects addressing
modes and expands macros and loops. Each visit records its source node, scope,
logical PC, loop bindings and an optional replacement node in AssemblyPlan.
The compiler reopens the AST to interpret each entry, evaluate expressions,
write bytes, map addresses to source and queue files.

The first experiment separates fixed-width layout and encoding from that
tree. Z80 forms have a known size once the parser chooses the instruction
row. This lets us compare addresses and bytes before changing any variable
width decisions. The second experiment adds 6809 addressing choices and
resolves indexed repeats and macro parameters at each visit.

## Direct Rust producers

The [gazm-ir crate](../gazm-ir/src/lib.rs) belongs to the Gazm workspace.
It has no external dependencies. The [producer tests](../gazm-ir/tests/producer.rs)
construct programs entirely in Rust, including a forward branch inside a
repeat. The API is experimental.

1. Choose a source handle and implement `Instruction` for the target's typed
   operands. Set the associated state type to `()` for fixed encodings, or
   supply a default layout state and implement `select`. A handle could be a source span ID or a compiler instruction ID.
2. Create a `Program`, allocate labels and push statements. Label and expression
   IDs belong to this program. Bind each referenced label exactly once.
3. Use `Value` for an integer, a label address or the statement PC. For
   compound expressions, pass a flat postfix stream to `Program::expression`.
   The program checks stack shape and owns the terms. A single operand stays
   inline. The frontend and IR share integer operations. Arithmetic and shifts
   explicitly use release wrapping semantics even in debug builds. Division
   rejects zero and signed overflow.
4. Call `layout(budget)` to assign addresses. A repeat owns its body once.
   A visit stores a reference and its address range. Memory for visits grows
   with emitted statements. The budget includes non-emitting statements.
   The current nesting limit is 64 calls and repeats combined.
5. Call `Layout::emit` with a sink receiving the source handle, logical PC
   and bytes. The encoder resolves labels against this layout. Emission
   checks the byte count before handing a statement to the sink. Buffer
   writes when the caller needs atomic output on errors.

## Per-visit bindings and width selection

A repeat lowers to one body. The count is an IR value and may read an outer
index or macro parameter. Each indexed iteration allocates one frame shared
by all its statements. A macro body is lowered in the semantic scope of its
call site. Arguments are stored as expressions in the caller's scope. When
an argument references a forward label, emission can resolve it with the
original caller PC and parent bindings. Slot numbers are lexical and can be
reused after leaving a block. A repeated call reuses its lowered body.

The production assembler also rebinds macro parameters on each visit.
Previously a macro called inside an indexed repeat could retain the first
iteration's argument during both sizing and replay.

`Instruction::select` can return a replacement for the current visit.
The [6809 backend](../gazm/src/cpu6809/ir.rs) tracks `SETDP` across the walk
and uses the same indexed width rules as the production sizer. For example,
`lda i*i*i*5,x` for indices 0 through 3 selects zero, 5-bit, 8-bit and
16-bit offsets. Only selected replacements occupy the separate encoding
vector. A forward address unknown at selection stays extended even if it
later lands on the current direct page. This is a single layout pass.

## Gazm verification

Build a separate test binary from the workspace root.

```sh
cargo test -p gazm-ir -p gazm --features ir-verify
cargo build --release -p gazm --bin gazm --features ir-verify
gazm_bin="$PWD/target/release/gazm"
```

In a disposable copy of the Pac-Man fixture run the following commands.

```sh
GAZM_VERIFY_IR=1 "$gazm_bin" build --timings ir.jsonl
cmp maincpu.bin rebuilt.bin
GAZM_VERIFY_IR=1 "$gazm_bin" build modular.toml --timings ir.jsonl
cmp maincpu.bin rebuilt.bin
```

The feature enables verification automatically in Gazm's Z80 unit tests.
CLI verification requires both the feature and the environment variable.
Check the timing log for `ir_lower`, `ir_layout` and `ir_verify` to confirm it ran.
The CLI checks Z80 and 6809 targets. On Stargate it checks the 6809 main
program while the 6800 sound target continues down the existing path.
Run the same build command in a disposable Stargate checkout and compare
all ROMs with the reference. See [driver tests](../gazm/tests/ir.rs) for
small programs with independently specified bytes.

[Lowering](../gazm/src/assembler/ir.rs) runs before normal sizing, so forward
labels cannot borrow their final addresses from the old plan. The
[Z80 encoder](../gazm/src/cpu_z80/ir.rs) shares the ISA rows and register
field definitions with the existing encoder. Layout has a one-million
statement budget in the verifier. Each emitting visit must agree with
the old source node, PC and final memory bytes. The final PC must agree too.
The original compiler handles output files, metadata and diagnostics.

This comparison assumes flat memory without overlapping writes. It covers
instructions, resolved equates, labels, integer operands, origins, sections,
byte and word data, strings, reservations, indexed repeats and macro calls.
The semantic layer provides symbol identities and struct sizes. The original
assembler handles assertions, reference files, section bounds and output
directives. No AST or plan is required by the IR encoder. Unsupported
emitting statements fail verification. The comparison does not yet cover
physical offsets, overlapping writes, metadata or diagnostic equivalence.

## Initial fixed-width measurement

Baseline Gazm `6dff83c`, sibling crates `bae8609`. Release builds used
default workers, fresh CLI processes, four warmups and 60 shuffled measured
runs per case. Disk AST caching was disabled. Each build wrote the combined
ROM and four chip images, all checked against the fixture. Median wall times
include startup and writes. Peak RSS is the median of 12 separate runs
after three warmups with macOS `/usr/bin/time -l`.

| Layout | Baseline | Branch default | Both paths | Default / both peak RSS |
| --- | ---: | ---: | ---: | ---: |
| Single listing | 4.91 ms | 4.92 ms | 5.22 ms | 12.06 / 12.63 MiB |
| Modular | 4.52 ms | 4.57 ms | 4.86 ms | 12.34 / 12.72 MiB |

Separate 25-run timing samples measured 0.15–0.16 ms for lowering,
0.02 ms for layout and 0.10 ms for encoding plus comparison. These
measurements include both pipelines and cannot predict standalone IR speed.

## 6809 and Z80 comparison

Baseline Gazm `a13fca4` and sibling crates `bae8609`. Local median wall time
in milliseconds for 60 shuffled fresh release processes per case after five
warmups, including file writes, with the optional disk cache off. The harness
checked the ROMs after each run. This measures the cost of verification,
not a standalone IR build.

| Project | Previous default | Updated default | Both paths |
| --- | ---: | ---: | ---: |
| Stargate | 10.01 | 9.86 | 11.56 |
| Pac-Man single listing | 4.78 | 4.75 | 5.04 |
| Pac-Man modular | 4.70 | 4.68 | 4.98 |

A separate 24-run timing sample for Stargate measured 0.816 ms to lower,
0.234 ms to lay out and 0.282 ms to encode and compare the main program.
All 12 main ROMs and the sound ROM matched, including a separate warm-cache
run. The sound target uses the existing 6800 path.

## Next milestones

- Compare source maps, physical offsets, section bounds and failed builds.
  Preserve the include and macro call chain alongside source locations.
- Add structured conditionals, range loops, while loops, break and continue.
- Compare a standalone IR build with equivalent output work before switching
  defaults. Consider relaxation with convergence checks separately from
  compatibility mode.

### Later work on speed diagnostics

Prioritise execution cycles. An optional hot-routine annotation could focus
LSP hints on a sprite printer. Use separate test cases for sparse, opaque,
transparent and clipped inputs with pixel assertions and existing
`assert cycles` budgets. An annotation would request analysis. Only explicit
test budgets would fail a test. No annotation is implemented yet.

After a successful assembly, collect suggestions from resolved visits before
the plan is dropped. Report the cycle difference per path and use size as a
secondary metric. Include indexed effective-address costs and distinguish
taken and untaken branches. Check every expansion of a source statement.
A code action must preserve flags, addressing and valid layout across visits.
Suppress automatic edits for timing-sensitive code and byte-exact builds.
Keep measured trace savings distinct from static estimates.
