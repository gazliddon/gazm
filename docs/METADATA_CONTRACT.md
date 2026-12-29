# Gazm metadata contract (artifacts + reader library)

Status: **implemented** — the writer side (gazm) emits v5 artifacts with the
`TargetInfo` header behind the `metadata` switch; the reader library
(`gazm-metadata`) is built and tested against this document. The consumer
(the `williams-emu` Stargate emulator's in-app debugger) path-depends on the
reader.

## 1. Use case and intent

`williams-emu` is a cycle-accurate Stargate (Williams 6809) emulator with an
in-app debugger. The debugger needs, from a gazm build of a game:

- **Symbol queries** — resolve an address to the nearest symbol (for
  disassembly annotations), a name to its address (breakpoints by symbol),
  and list symbols in an address range.
- **Source lookups** — map an address to `(file, line)`, map `file:line` to
  addresses (breakpoints in source, step-until-line), and load the actual
  source line text (the map stores absolute paths; they resolve on the
  developer's machine).
- **Instruction-boundary map** — a sorted index of instruction start
  addresses so the disassembler can seed its decode and annotate each
  instruction with its source line.
- **Per-target identity** — a game like Stargate is a *multi-target* build:
  the main board (`stargate`, 6809) and the sound board (`sound`, 6800)
  each produce their own `.map`/`.sym` pair. The artifacts must identify
  which target/CPU they belong to so the debugger can pick the right
  disassembler and keep address spaces separate.

The reader must be **a small library with minimal dependencies** so the
emulator can link it without pulling in the full gazm CLI/assembler stack
(clap, termimad, logos, ariadne, ...). Writer and reader live in the same
repo so the format cannot drift, and the reader is tested by round-tripping
against the writer plus the real Stargate artifacts.

## 2. Non-goals

- No assembler, evaluator, LSP, or rendering functionality in the reader.
- No dependency on the grl-sources/grl-symbols types leaking into the
  reader's *public* API — the reader owns plain data types
  (`Symbol`, `SourceLocation`, `InstructionBoundary`, `Section`).
  The grl crates may be used internally for deserialization only.
- No new filesystem behavior beyond explicit, caller-driven source loads.

## 3. Artifact envelope (current, v3)

Both artifacts share one envelope written by `encode_artifact` in
`gazm/src/assembler/writers.rs`. Little-endian:

| Bytes | Meaning |
| --- | --- |
| 0..4 | Magic: `GZSY` for symbols, `GZMP` for source maps |
| 4..6 | Format version (`u16`), 3 without a header, 4 or 5 with a header |
| 6..8 | Flags (`u16`), bit 0 indicates a header |
| 8..16 | Length of the entire body after byte 15 (`u64`) |
| 16.. | Optional header length and header, then the bincode 1.x payload |

Payloads:

- `.map` (`GZMP`): `SourceDatabase` (grl-sources). After
  `bincode::deserialize`, call `rebuild_indexes()` (the derived serde
  impl skips runtime caches).
- `.sym` (`GZSY`): `SymbolTree` (grl-symbols) via its manual
  `Serialize`/`Deserialize` impl (`Seriablizable` mirror). Deserializing
  rebuilds the internal tree.

Consumers reject unknown magic, versions, flags, or payload lengths before
bincode.

## 4. Artifact envelope: `TargetInfo` header (v4 bincode, v5 named map)

One file per target: `<target>.meta`. It is the source-map envelope
(`GZMP`) and the symbols envelope (`GZSY`) **concatenated back to back**;
each envelope is the same fixed 16-byte header + optional `TargetInfo`
block + payload described below. The reader locates each envelope by
magic (`find_envelope`) and validates the declared length. The old
two-file `<target>.map` + `<target>.sym` layout is **deprecated** (the
reader still exposes `Target::load(map_bytes, sym_bytes)` for old files).

Bit 0 of the reserved `flags` u16 = header present. Headerless files stay
version **3** so existing consumers see no change. Header-bearing files
are version **4** (frozen bincode layout) or **5** (rmp-serde named map —
the current format).

```rust
pub struct TargetInfo {
    pub target_name: String,        // e.g. "stargate", "sound"
    pub cpu: CpuKind,               // serde enum: 6809 / 6800 / 6502 / 65c02 / Z80 / 68000 / Jagrisc
    pub mem_size: usize,            // e.g. 94208, 65536
    pub exec_addr: Option<usize>,   // entry point (already in SourceDatabase; lift it)
    pub bin_references: Vec<BinReference>,  // { file: PathBuf, addr: usize }
    pub checksums: Vec<RomChecksum>,        // { name, addr, size, sha1 }
    pub sections: Vec<Section>,             // named memory regions (see §6)
    pub tool_version: String,       // gazm version that wrote the file
    pub struct_sizes: Vec<StructSize>,      // { name, size } per struct
}
```

Compatibility: v3 files (no header, flags = 0) must still load; the reader
returns `TargetInfo = None` for them. v4 files (gazm ≤ 0.11.0, bincode,
positional, no `struct_sizes`) must still load — the reader keeps the
frozen v4 layout as a compat struct and decodes those with empty
`struct_sizes`.

The writer reserves the length fields and fills them after encoding each
block directly in the envelope. A v5 header begins with its little-endian
byte length (`u64`), followed by the MessagePack named map written by
`rmp_serde::encode::write_named`. The payload follows immediately and uses
`bincode::serialize_into` with the existing bincode 1.x encoding.

Readers default missing fields and ignore unknown fields so the named
header can evolve. Keep existing field names and order.

`struct_sizes` is a plain name→size list (`Proc -> 15`); the debugger can
ignore it until it displays structs.

## 5. Config: one option for "write metadata or nothing"

One option per target, either the boolean switch or an explicit bundle
file name (the reader looks the bundle up by the configured name, so
keep it `<target>.meta` unless the reader follows):

```toml
[[targets]]
name = "stargate"
metadata = "stargate.meta"   # explicit bundle file (build directory)
# metadata = true            # derived name: <target>.meta
# metadata = false / absent  # write nothing
```

- `metadata = true` writes the whole bundle: one file `<target>.meta`
  (source-map + symbols envelopes concatenated, v5 headers) relative to
  the build directory.
- `metadata = "<name>"` writes the same bundle to the configured file,
  resolved to the same build directory.
- `metadata = false`/absent writes nothing — no file, no header.
- The migration is complete: the old per-target `source-mapping`/
  `syms-file` explicit paths are **removed**, and the two-file
  `.map`/`.sym` layout is removed in favour of the single `.meta`
  bundle.
- `as6809_sym` removed (it was unused).

## 6. Sections: from the assembler, not the config

The `[sections]` TOML block in `gazm.toml` is **dead config**: nothing
parses it (`TomlConfig`/`Opts` have no sections field; `SectionToml` in
`sections.rs` is unreferenced; `Sections::from_file` is never called).
Remove it and `SectionToml`.

The real sections come from the in-source `section` directive, e.g.:

```asm
;; src/core/main.gazm
section lo_rom
section dp_ram, start = BGSAV
```

`Section(name)` is a real AST node; the sizer tracks
`SectionDescriptor { name, logical_range, physical_range, access_type }`
(already serde-able). Persist the final descriptors into the v4 header's
`sections` field. This gives the debugger named memory regions and
read-only/read-write hints for free.

## 7. Reader library: `gazm-metadata`

A new small crate in this workspace. Dependencies: `bincode`, `serde`,
and internally `grl-sources` + `grl-symbols` (deserialization only).
No CLI, no assembler deps.

Public API (plain owned types; no grl types leak):

```rust
// envelope
pub fn decode_artifact(bytes: &[u8], expected: Magic)
    -> Result<Artifact<TargetInfo>>;      // validates magic/version/flags/len

// per-target bundle
pub struct Target {
    pub info: Option<TargetInfo>,
    pub source_map: SourceMap,
    pub symbols: Symbols,
}
impl Target {
    pub fn load(map_bytes: &[u8], sym_bytes: &[u8]) -> Result<Target>;
    // validates both envelopes; if both have TargetInfo, they must agree
    // on target_name + cpu (+ version)
}

// queries
pub struct SourceMap { /* wraps SourceDatabase + rebuilt indexes */ }
impl SourceMap {
    pub fn location_at(&self, addr: usize) -> Option<SourceLocation>; // file, line
    pub fn instruction_boundaries(&self) -> &[InstructionBoundary];   // sorted by addr
    pub fn boundary_at(&self, addr: usize) -> Option<&InstructionBoundary>;
    pub fn addresses_for(&self, file: FileId, line: usize) -> Vec<usize>; // reverse
    pub fn source_text(&self, loc: &SourceLocation) -> Option<String>;    // on-demand load
}
pub struct Symbols { /* wraps SymbolTree */ }
impl Symbols {
    pub fn symbol_at(&self, addr: usize) -> Option<&Symbol>;        // nearest at-or-before
    pub fn exact_symbol(&self, addr: usize) -> Option<&Symbol>;
    pub fn address_of(&self, name: &str) -> Option<usize>;
    pub fn symbols_in_range(&self, start: usize, end: usize) -> Vec<&Symbol>;
}
pub struct InstructionBoundary { pub addr: usize, pub len: usize, pub file: FileId, pub line: usize }
```

Multi-target: a `Project` type holds `Vec<Target>` keyed by name; the
debugger loads one `Target` per emulated CPU. Each target's address space
is independent.

## 8. Tests the reader must pass

- Round-trip: `encode_artifact` (with and without `TargetInfo`) ->
  `decode_artifact` -> identical data.
- Real-file fixtures: `stargate.map`/`stargate.sym` (6809, multi-section)
  and `sound.map`/`sound.sym` (6800) must load; spot-check known symbols
  (e.g. the reset/IRQ vectors) and known source locations.
- v3 (no header) and v4 (header) both load; mismatched map/sym pairs are
  rejected when both carry headers.
- `instruction_boundaries()` is sorted; every boundary's source line
  resolves.

## 9. Implementation order (writer side)

1. ✅ Remove dead `[sections]` config + `SectionToml`; wire in-asm sections
   into the artifact payload (v4 header). `sections.rs` now holds only
   `SectionDescriptor`; the sizer persists the final descriptors into
   `AsmOut.sections`.
2. ✅ Add `TargetInfo` + optional header to `encode_artifact`; version is 4
   with the header, 3 without (so v3 output stays byte-compatible with
   existing consumers); flag bit 0 advertises the header.
3. ✅ Replace `source-mapping`/`syms-file` with the single `metadata`
   switch (explicit paths kept for back-compat during migration).
4. Expose `gazm-metadata` from this workspace; williams-emu path-depends
   on it and consumes it in the debugger.

## 10. Roadmap: snapshot container (open)

The single `<target>.meta` bundle is metadata only. A future direction is
an **optional distributable snapshot**: the same bundle inside a **zip**
container that also carries the source files read during the build, the
project `gazm.toml`, and the ROM outputs — one file the debugger can
open for source display, symbol lookup, *and* ROM loading.

Proposed layout (when implemented):

```
<target>.meta  (a zip)
├── metadata/map      GZMP envelope (source map, v5 header)
├── metadata/sym      GZSY envelope (symbols, v5 header)
├── source/**.gazm    the files read during the build
├── gazm.toml
└── roms/<outputs>    the binary outputs
```

Design notes:

- The GZMP/GZSY envelopes stay exactly as specified in §3/§4 — the zip
  container only frames them; `find_envelope` keeps working on the zip
  entries. The envelope's magic/version/flags move up to the container.
- Zip, not a custom archive: per-entry compression (source ~10:1, ROMs
  2–3:1, metadata ~6:1 — a full stargate snapshot is ~3 MB raw, ~530 KB
  gzipped), and every tool can open it.
- Compression only pays off once source/ROMs are included; the current
  metadata-only bundle stays raw bincode envelopes (local reads are
  faster than decompress).
- The debugger reads source/ROM entries on demand; metadata-only loads
  (the `gazm-metadata` library) never open the container.

   on it and consumes it in the debugger.

## Live source facts for the workbench

Use the Rust API when the workbench needs source-level context beyond a
saved image. This is an opt-in, in-memory interface. The saved metadata
format and the gazm-metadata reader are unchanged.

```rust
let asm = gazm::assembler::Assembler::assemble_with_facts(opts)?;
if let Some(facts) = asm.asm_out.source_facts.as_deref() {
    for site in &facts.symbols {
        let symbol = asm.get_symbols().get_symbol_info_from_id(site.id)?;
        let info = asm.get_source_info(&site.origin.position)?;
        println!("{:?} {:?} {} {:?} {}:{}",
            facts.target, site.role, symbol.scoped_name(), symbol.value,
            info.file().display(), site.origin.position.line() + 1);
    }
}
```

- Assemble one target at a time with its resolved options. The caller owns
  build order and input availability. The API emits no project files.
  Use the normal IR backend and a successful assembly. This entry point
  keeps the full source tree and bypasses file-IR compaction.
- Keep the target, CPU and project identity alongside every result. The
  numeric symbol and file IDs are local to this assembly. Persist qualified
  names and resolved file paths with their positions across builds.
  A label, assignment and reference have different `SymbolRole` values.
  A matching numeric value is insufficient to identify an entry point.
- Positions have zero-based line and column and a half-open byte range in
  the assembler's source snapshot. An origin's include sites run from
  outermost to innermost. Macro references identify their expansion where
  available. Look up the expansion's call, declaration and scope in
  `facts.expansions`. Preprocessor-generated spans refer to the expanded
  snapshot where the frontend has no original mapping.
- `facts.writes` records emitted data and instructions in visit order with
  half-open logical and physical ranges. Repeats and overwrites retain
  separate entries. A reservation emits no bytes. Follow each write's
  `macros` indices in outermost-first order. Use the output chunks in
  `asm.asm_out.bin_to_write_chunks` to relate memory ranges to files.
- These facts describe source and assembly. Classify register effects,
  memory reads and writes, dispatch targets and runtime reachability in
  the workbench. A symbol reference alone does not establish any of them.
