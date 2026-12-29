# Assembly IR

Gazm lowers the semantic AST to the same intermediate representation for
Z80, NMOS 6502, 6800, 6809, 68000 and Jaguar RISC. Layout resolves labels,
selects instruction widths and records visits to active statements. Emission
replays those visits through the target encoder and binary writer. Source
handles connect diagnostics and metadata to the original statements.
An IR failure stops assembly. Gazm never retries an error with the legacy assembler.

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
   with visited statements. The budget charges statements, fill elements and iterations
   as they run, including non-emitting work. Nesting is limited to 64 levels.
   A while loop also has a limit of 65,536 iterations.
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
original caller PC and parent bindings. Gazm assigns each binding a slot for debugger
export and tracks which slots are in scope. A repeated call reuses its lowered body.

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

## Running Gazm with the IR

Build the release binary from the workspace root.

```sh
cargo test -p gazm-ir -p gazm
cargo test -p gazm --features ir-verify
cargo build --release -p gazm --bin gazm
gazm_bin="$PWD/target/release/gazm"
```

In a disposable copy of the Pac-Man fixture run the following commands.

```sh
GAZM_VERIFY_IR=1 "$gazm_bin" build --timings ir.jsonl
cmp maincpu.bin rebuilt.bin
GAZM_VERIFY_IR=1 "$gazm_bin" build modular.toml --timings ir.jsonl
cmp maincpu.bin rebuilt.bin
```

To run the IR alone in the same directory, use a separate timing log.

```sh
"$gazm_bin" build --timings only.jsonl
cmp maincpu.bin rebuilt.bin
"$gazm_bin" build modular.toml --timings only.jsonl
cmp maincpu.bin rebuilt.bin
```

Ordinary builds use the IR. The following diagnostic switches are mutually
exclusive. The optional Cargo feature `ir-verify` turns on differential
checking in Gazm unit tests only.

- `GAZM_LEGACY=1` runs the AST sizer and compiler for comparison.
- `GAZM_IR_ONLY=1` retains the old strict switch and rejects the unsupported
  65C02 CPU setting. This setting otherwise keeps its legacy path.
- `GAZM_VERIFY_IR=1` lowers and lays out the IR before the existing sizer
  binds addresses. The existing compiler writes the files. The verifier
  records each write before a later statement can overwrite it. It checks
  source handles, logical PCs, physical destinations, byte counts and
  contents in order, then section ranges and the final PC and offset. This
  extra write trace exists only during verification. Look for
  `ir_lower`, `ir_layout` and `ir_verify` alongside `sizing` and `emission`.
- The default path bypasses the existing sizer, AssemblyPlan and compiler.
  Look for `ir_lower`, `ir_layout` and `ir_emission` on every target.
  The frontend still produces a semantic AST. The [output adapter](../gazm/src/assembler/ir/output.rs)
  uses source handles for diagnostics and mappings and shares Gazm's
  binary writer and output queue. The IR library itself has no AST dependency.

The [lowerer](../gazm/src/assembler/ir.rs) supports Z80, 6809,
[NMOS 6502](../gazm/src/cpu6502/ir.rs), [6800](../gazm/src/cpu6800/ir.rs),
68000 and Jaguar RISC.
It handles integer and floating-point expressions, built-in maths functions, resolved equates, labels, sections, origins,
byte and word data, big-endian longs and quads, alignment, fills, strings,
reservations, overlapping `grabmem` copies, macros and indexed repeats.
Layout selects one conditional arm, walks half-open ranges and retests
while conditions at the current PC. Break and continue propagate through
nested blocks to the nearest loop. Gazm gives each target a million units
of layout work. A large range can break early without allocating its full
iteration count. Both arms must be representable during lowering.

`Layout::replay` includes non-byte visits, so the output adapter can
restore section addresses, skip reservations and execute directives such
as `put`, `exec`, `writebin`, reference checks, messages and assertions.
Frame bindings supply debugger symbols. [Driver tests](../gazm/tests/ir.rs)
compare independently specified output bytes, decoded symbols, execution
addresses, instruction boundaries and the phases run by each mode.
A relocated instruction test resolves the same source line by logical
and physical address, overwrites a later byte and resumes a section.
Both paths still describe sections using logical ranges in the metadata
header. Individual source mappings carry the physical addresses.

## 6502 and binary includes

The 6502 encoder selects zero page when the operand is known to fit during
layout. Forward references retain their absolute form. Branch displacements
wrap at the 16-bit PC boundary. Undocumented instructions require the
target setting `allow-undocumented = true`. Round-trip tests exercise all
256 opcode values. The 65C02 remains outside the IR path.

Lowering reads the entire file for `incbin`, including for a partial
include. A slice evaluates its offset and count in the current loop or
macro frame and checks the half-open range. A read failure is reported only if layout visits the include.
A future per-file IR cache would need to track those inputs or defer
loading them. The current `--ast-cache` stores parsed trees.

In a disposable copy of the Dropzone project run

```sh
GAZM_VERIFY_IR=1 "$gazm_bin" build
cmp expected.bin rebuilt.bin
"$gazm_bin" build --timings only.jsonl
cmp expected.bin rebuilt.bin
```

## Default rollout

Fresh release CLI processes, default Rayon settings, five warmups and 60
shuffled measurements per mode. These medians include output writes.
Each run recreated and checked every output file. Separate timing runs
confirmed the normal builds ran only IR phases after semantic analysis.

| Project | Legacy (ms) | IR default (ms) |
| --- | ---: | ---: |
| Dropzone | 6.36 | 6.22 |
| Stargate including sound | 10.22 | 10.27 |
| Pac-Man single file | 5.79 | 5.74 |
| Pac-Man modular | 4.23 | 4.19 |
| T2K | 9.33 | 10.02 |

The main T2K target spent 0.86 ms lowering, 0.52 ms in layout and 0.55 ms
emitting. All 12 targets matched legacy symbols and instruction boundaries.
The ROM check covers 117,210 bytes. Missing DIGITS.S and OBJ2D.DAT account
for the 5,808 bytes excluded from the comparison.

## Historical measurements

In the benchmark tables below, “Default” refers to the legacy assembler at the time of measurement. “IR only” is now the normal build path.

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
run. That run still used the original 6800 backend for sound.

## Standalone release comparison

All modes used the same feature-enabled release executable and default
Rayon settings. Each cell is the median elapsed time in milliseconds over
60 shuffled fresh processes after five warmups per mode. Each run included
file writes. The harness removed old outputs before timing and checked all
13 Stargate ROMs or the 16,384-byte Pac-Man image afterwards. Cached rows
use a warm `--ast-cache`. The other rows disable Gazm's disk cache.

| Project | Default | IR only | Both paths |
| --- | ---: | ---: | ---: |
| Stargate | 9.005 | 9.430 | 10.622 |
| Pac-Man single | 4.659 | 4.869 | 5.111 |
| Pac-Man modular | 4.296 | 4.385 | 4.582 |
| Stargate cached | 8.422 | 8.849 | 10.134 |
| Pac-Man single cached | 3.811 | 3.889 | 4.112 |
| Pac-Man modular cached | 3.890 | 4.012 | 4.271 |

A separate 24-run sample measured 0.922 ms for lowering, 0.377 ms for
layout and 0.772 ms for emission on Stargate's main target. Its default
sizing and emission took 0.778 ms and 0.887 ms. Decoded scoped symbol
names and values matched for all 3,975 main and 321 sound symbols. The
12,591 main and 699 sound instruction boundaries matched by address,
length, file ID and line.

## Release comparison after adding the 6502

Same methodology as the standalone comparison above. Each Dropzone
run also checked all 46,816 bytes against the reference.

| Project | Default | IR only | Both paths |
| --- | ---: | ---: | ---: |
| Dropzone | 5.866 | 6.187 | 6.720 |
| Stargate | 9.213 | 9.648 | 11.028 |
| Pac-Man single | 4.573 | 4.652 | 4.929 |
| Pac-Man modular | 4.338 | 4.487 | 4.751 |
| Dropzone cached | 5.677 | 5.914 | 6.589 |
| Stargate cached | 8.157 | 8.612 | 9.891 |
| Pac-Man single cached | 3.960 | 4.066 | 4.350 |
| Pac-Man modular cached | 3.927 | 4.005 | 4.323 |

Dropzone took 0.663 ms to lower, 0.126 ms to lay out and 0.272 ms to
emit in a separate 24-run sample. A build with metadata enabled matched
2,139 scoped symbols and 9,086 instruction boundaries.

## Jaguar CPU support

The [Jaguar adapter](../gazm/src/assembler/ir/jaguar.rs) passes resolved
operands to the same word encoders as the existing compiler. The IR
resolves the operands and the PC independently for each visit. 68000
selection handles branch widening, absolute width and the MOVEQ shortcut.
The JRISC encoder stores the MOVEI immediate low word first. Branches
use word displacements from the following instruction. MadMac padding
precedes a data label on the same line. A label on its own line retains
the original address.

The paths share CPU rules, so differential comparison alone cannot catch
an error in a shared encoder. The driver tests specify expected bytes and
the [T2K validator](../scripts/check-t2k.py) checks an independent cartridge.
With the feature-enabled executable built above, run from the workspace root

```sh
python3 scripts/check-t2k.py "$source" "$sdk_inc" "$rom" --gazm "$gazm_bin"
GAZM_VERIFY_IR=1 python3 scripts/check-t2k.py "$source" "$sdk_inc" "$rom" --gazm "$gazm_bin"
```

Both modes verified 117,210 cartridge bytes from three 68000 and nine
JRISC targets. The January 1994 archive lacks DIGITS.S and OBJ2D.DAT,
leaving 5,808 bytes outside this check. With metadata enabled separately,
all 6,964 scoped symbols and 22,714 instruction boundaries matched between
the default and standalone paths across those targets.

### Release comparison with Jaguar support

Median milliseconds for 60 shuffled fresh builds per mode after five
warmups, default Rayon settings, disk cache off. Output files were removed
before timing and checked afterwards. The prepared T2K benchmark listed
the nine GPU targets before the loader, video and main targets. Each
build reproduced all 14 output files. The previous default at 7388bc1
measured 9.209 ms for T2K in the same run.

| Project | Default | IR only | Both paths |
| --- | ---: | ---: | ---: |
| T2K | 9.148 | 10.314 | 11.954 |
| Stargate | 9.051 | 9.328 | 10.634 |
| Dropzone | 6.065 | 6.150 | 6.893 |
| Pac-Man single | 4.484 | 4.543 | 4.882 |
| Pac-Man modular | 4.237 | 4.245 | 4.571 |

A separate 24-run sample for the T2K main target gave 1.194 ms to lower,
0.511 ms for layout and 0.587 ms for emission. The default sizer and
compiler took 0.681 and 0.744 ms.

### Storage and lowering

The statement vector reserves two slots per three semantic nodes, rounded
up. The measured ratio ranged from about 35% to 65%. T2K main produced
25,874 statements from 57,817 nodes. A one-third estimate still needed
a reallocation. Layout reserves one visit per top-level statement up to
the work budget. Loop counts never determine initial capacity.

Single-value data directives store a value inline. Simple operands bypass
the postfix scratch buffer. Batch builds omit source-only markers when
source maps are disabled. The binary writer copies complete blocks when
safe and retains byte checks for reference files and watches. Together
these changes reduced main-target lowering from 1.456 to 1.247 ms and
emission from 0.824 to 0.605 ms in a separate paired run. Increasing the
reservation alone accounted for about 0.08 ms of that lowering improvement.
Jaguar instructions remain boxed to keep the common statement small.
Inlining the whole instruction made little difference to elapsed time.

### Shared lowering improvements

The [label index](../gazm/src/assembler/ir/labels.rs) uses a vector for
dense root-scope symbol IDs. Nested scopes and sparse IDs use the full
scope and symbol pair as a hash key. The number of live symbols bounds
the initial allocation even if an ID is very large. The T2K main target
used the root scope for all 8,952 label lookups. Stargate used it for
9,681 of 10,003. Data directives reserve the parsed element count before
lowering their operands. The Jaguar adapter also fills its inline operand
buffers directly during lowering and encoding.

The following release comparison pairs the standalone IR at `91e6f1c`
with the updated standalone IR. Times are local medians in milliseconds
from 100 shuffled fresh builds after five warmups. The CLI used default
Rayon settings with the disk cache off. Each run included writing fresh
outputs and checked them outside the timing window. Lowering times are
from a separate 40-run sample and refer to the main target, excluding
concurrent GPU and sound targets.

| Project | Lower before | Lower after | Build before | Build after |
| --- | ---: | ---: | ---: | ---: |
| T2K | 1.203 | 0.804 | 10.244 | 9.699 |
| Stargate | 0.774 | 0.543 | 9.377 | 9.039 |
| Dropzone | 0.643 | 0.485 | 6.283 | 6.072 |
| Pac-Man single | 0.141 | 0.104 | 5.044 | 4.952 |
| Pac-Man modular | 0.143 | 0.099 | 4.771 | 4.685 |

T2K's updated standalone build had a 10.098 ms 90th percentile. The
default assembler measured 9.029 ms median in the same run. The cartridge
checks and all 12 targets' symbols and instruction boundaries still matched.

### Per-file IR cache feasibility

The existing [disk cache](../gazm/src/frontend/disk_cache.rs) stores
immutable parsed trees for 6800, 6809, 6502 and Z80. It bypasses the
Jaguar targets. No lowered IR is persisted. A file hash and parse options
alone cannot identify a reusable instance of today's lowered program.
It already contains project-specific symbol IDs, macro slots, source
handles, resolved equates and binary include contents.

A reusable object would store local labels, unresolved symbol references,
expressions, relative source positions and include requests. Rebind those
to each inclusion context, then run layout and emission. Version the
record against the ISA tables and dialect. Defer binary reads or track
those dependencies as well. Measure decode and rebinding against fresh
lowering before adding another cache format. Test edits to caller equates,
macro definitions and binary inputs with the including file unchanged.

## Next milestones

- Compare per-file rebinding and decode costs with the measured lowering times before committing to an IR cache.
- Preserve include and macro call chains for diagnostics and broaden
  directive and failure coverage.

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
