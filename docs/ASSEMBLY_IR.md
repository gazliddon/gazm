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
width decisions.

## Direct Rust producers

The [gazm-ir crate](../gazm-ir/src/lib.rs) belongs to the Gazm workspace.
It has no external dependencies. The [producer tests](../gazm-ir/tests/producer.rs)
construct programs entirely in Rust, including a forward branch inside a
repeat. The API is experimental.

1. Choose a source handle and implement `Instruction` for the target's typed
   operands. A handle could be a source span ID or a compiler instruction ID.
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
   The current nesting limit is 64 repeats.
5. Call `Layout::emit` with a sink receiving the source handle, logical PC
   and bytes. The encoder resolves labels against this layout. Emission
   checks the byte count before handing a statement to the sink. Buffer
   writes when the caller needs atomic output on errors.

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
Other targets continue down the existing path.

[Lowering](../gazm/src/assembler/ir.rs) runs before normal sizing, so forward
labels cannot borrow their final addresses from the old plan. The
[Z80 encoder](../gazm/src/cpu_z80/ir.rs) shares the ISA rows and register
field definitions with the existing encoder. Layout has a one-million
statement budget in the verifier. Each emitting visit must agree with
the old source node, PC and final memory bytes. The final PC must agree too.
The original compiler handles output files, metadata and diagnostics.

This comparison assumes flat memory without overlapping writes. It covers
instructions, resolved equates, simple labels, integer operands, origins,
byte and word data, strings, reservations and constant unindexed repeats.
Unsupported statements fail verification. The test does not compare metadata
or file extraction independently. Origins and counts still use Gazm's
evaluator at lowering time. No AST or plan is required by the IR encoder.

## Local measurement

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

## Next milestones

- Give indexed repeats and macro parameters per-visit expression bindings.
  Preserve source attribution for includes and macro calls.
- Introduce encoding choices with a convergence check for 6809 indexed and
  direct addressing. Test the same instruction choosing different widths
  on successive visits.
- Compare source maps, physical offsets, section bounds and failed builds
  before switching any default. Migrate other backends incrementally.
