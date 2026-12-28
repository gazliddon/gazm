# 6502 project analysis

From the gazm-next workspace, use an existing TDB disk and a new destination.

```sh
cargo run -p gazm-analysis --example dropzone -- "/path/to/Drop Zone.d64" Dropzone
cp gazm-analysis/projects/dropzone/project.toml Dropzone/
cargo run -q -p gazm-analysis -- Dropzone/project.toml Dropzone/game.bin 0820 > Dropzone/game.gazm 2> Dropzone/references.txt
```

The example expects this disk release's first file and sector layout. It runs the loader with flat memory and models BASIC restart, two KERNAL calls and BRK dispatch. It stops before $0820. The chosen $0820–$BEFF range excludes the monitor and adjacent transfer code. This is a working boundary for analysis, with no claim that every byte is used. For other projects, omit the final hex origin to read a two-byte PRG header.

Use `cpu = "Cpu6502"` under `[[targets]]` in gazm.toml. The assembler chooses short forms when possible. Prefix addresses with < to force zero page or > to force absolute. Set `allow-undocumented = true` to enable NMOS mnemonics in Gazm and `allow_undocumented = true` in the separate analysis project for discovery. Alias encodings remain db directives. JAM stops execution. The CPU reports unsupported instructions for ARR, immediate LAX, XAA and unstable stores.

Project entries are addresses. The names table maps symbols to addresses. Each [[tables]] item has a name, start and length in bytes and prevents decoding that range. Each [[jump_tables]] item describes a run of three-byte JMP stubs. Each [[comments]] item contains an address and text. Source references and suggested terms stay separate from address assignments. Mark io_visible only when the code accesses I/O at $D000–$DFFF. Register names come from assets/c64.gazm.

Indexed addresses are candidates. Static analysis cannot determine every effective address, table extent or interrupt destination. Backward branches can indicate loops. A local label becomes global when a reference crosses a global definition. Unreached bytes are emitted as data.

## Mutable 6502 vectors

Declare `dynamic_vectors = [0xa918, 0xa91b]` at the top of a project to follow adjacent pairs of immediate LDA and absolute STA that fill both bytes of those pointers. Either byte order is accepted. Only decoded instructions participate. Discovered targets are analysed recursively and emitted as low and high label expressions. VectorLow and VectorHigh references identify the immediate load sites. This pattern cannot identify computed, indexed or nonadjacent assignments. Page-end pointers are excluded because of NMOS indirect JMP wrapping. Inspect the resulting paths against execution traces.

Use `[[constants]]` with name, value and sites to give particular immediate instructions symbolic operands. For example, sites = [0x0877] refers to the opcode address. A constant and an inferred pointer expression cannot share a site.

## Local names and routine headers

Use the address and scope reported by MCP source_quality. A scope is the nearest preceding global definition in the listing. Only branch targets whose references remain inside that scope can be local. Supply the bare name. Gazm emits `!wait_for_tick` and permits the same name under another global. Use `wait_frame_ticks.wait_for_tick` in MCP queries. An invalid scope, duplicate name in one scope or a header on data fails generation.

```toml
[[locals]]
scope = 0x0fb9
address = 0x0fbb
name = "wait_for_tick"

[[routines]]
address = 0x0fb9
summary = "Delay foreground execution while the display runs."
inputs = "X = ticks minus one (0 to 127)"
outputs = "X = $FF, Y preserved"
alters = "A, X, N, Z, C"
reads = "frame_tick"
requires = "An active interrupt must advance frame_tick"
```

Use one line per field. Reads, writes and requires are optional. Headers follow the global name when it changes. In declared jump tables a reviewed destination gives an unnamed JMP entry a name ending in _stub. Explicit names and the table base keep their names. Duplicate derived names receive an address suffix.

MCP routine_summary reports direct A/X/Y accesses and operand bases, including shared tails. Treat these as evidence for review. Check callers, stack restoration, flags, indexed ranges and indirect writes before recording the interface. The coverage report counts distinct JSR targets, including stubs. A header on a target does not count as a header on its stub. The automatic local count is separate from generated global targets.

## Uninitialised RAM

Declare workspace outside the image with `[[ram]]`. Give the start, length in addressable bytes and a single-line description. Omit name for individually labelled bytes and anonymous gaps. Supply a name for one contiguous reservation with base-relative operands. Explicit interior symbols remain available as relative equates.

```toml
[[ram]]
start = 0x0041
length = 20
description = "Foreground scratch"

[[ram]]
name = "cram"
start = 0xd800
length = 1024
description = "C64 colour RAM"
```

The generator uses org and rmb, then restores the image origin. The declarations emit no initial values. With C64 I/O visible, the colour window at $D800–$DBFF is the exception to the device exclusion. The 1,024 colour locations hold four bits each. A standard 40 × 25 display uses 1,000 of them.

A named C64 colour RAM window with visible I/O uses a fixed equate. In ordinary zero page, a decoded indirect pointer with a contiguous high byte in the same workspace gets rmb 2. High byte accesses use base + 1. Explicitly named high bytes retain their own declarations.

### Row-major operands

Declare a rectangular view at a named RAM base. All lists contain instruction addresses. This example uses the Dropzone title loop.

```toml
[[grids]]
region = "cram"
width_name = "SCREEN_WIDTH"
width = 40
rows = 25
counts = [0x81bc]
before_row = [0x81be, 0x81c1, 0x81c4]
```

The generator formats cell offsets as row times width plus column. Use before_row for verified indexed accesses one byte before a row, counts for immediate row spans and last_indices for the last zero-based index in a span. Use linear to retain raw offsets for page operations. Bytes beyond the grid retain their original offsets. Counts and indices are checked against the selected immediate and accesses against the declared bounds. Check the loop and its callers before asserting its indexing convention.

## Shared storage and routine-specific names

Use a reviewed alias when the same memory has different roles in different routines. The alias is a global equate. Only the listed instruction ranges use it in generated operands. Range ends are inclusive opcode addresses. Every range must refer to the storage and every byte of storage must already be in declared RAM. The generator rejects overlapping substitutions at the same instruction. Pointer high-byte operands use the alias plus one. The underlying address stays available to memory_usage and xrefs.

```toml
[[aliases]]
name = "pose_ptr"
address = 0x004a
length = 2
ranges = [[0x2a78, 0x2b03]]
```

Use relative_to with a named anchor to express a displaced base, for example the guard two bytes before a stamp table. Check the actual indices. The length selects operand bases and does not bound effective indexed addresses. Ranges describe instruction locations. A shared instruction with two different meanings at runtime still needs a neutral name.

An optional length_name on a named RAM reservation defines a reusable dimension. An indices list of existing constant names expresses fixed offsets symbolically. The same name and value may define several array sizes or grid widths. Conflicting definitions fail. Contiguous RAM declarations share an origin. If the first byte already has another reviewed name it remains as an equate to the block.

Grids can also use a global [names] symbol for a buffer inside the image. The grid must stay within data bytes. This preserves the original payload and its origin. Reviewed labels take precedence over inferred coordinates, and a selected alias takes precedence over a grid expression.

## Unrolled loads and stores

MCP source_quality reports repeat_candidates and a ranked repeat_review. Review the data layout before opting in. For example, a 15-row copy with two instructions per row uses this metadata.

```toml
[[repeats]]
start = 0x11f0
count = 15
index = "row"
bases = ["world_tiles", "play_screen"]
```

Each base names the start of a region used by one instruction. Bases may repeat. The generator checks 3–256 iterations of one to four documented 6502 LDA or STA instructions using absolute, absolute X or absolute Y addressing. Each position must retain its opcode and advance by a constant positive stride. Interior labels, comments and entry points interrupt a run. Use separate blocks around exceptions. The zero-based Gazm repeat expands at assembly time. The analysis graph, cross-references and disassembly retain each instruction. Always check the generated expressions and compare the rebuilt image byte for byte.
