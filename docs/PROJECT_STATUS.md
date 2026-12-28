# Project status and current goals

## What Gazm has already achieved

Gazm is a Rust assembler that can assemble the Stargate 6809 source and produce
binary-accurate ROM images. The Stargate build is the primary compatibility
fixture: after building Gazm from source, assemble Stargate and compare every
generated ROM against the fixture’s `roms.sha1` manifest.

The [draft 0.13.0 notes](RELEASE_NOTES_0.13.0.md) cover changes since
v0.12.2. Disk caching is optional for 6502, 6800, 6809 and Z80 projects. Work on a
long-lived check worker is paused. [Benchmarks and open memory questions](CHECK_PERFORMANCE.md)
record what was tested outside the product.

## Current goals

1. Understand and improve the quality of the existing assembler and emulator
   code.
2. Finish the multi-CPU assembler design while keeping the existing assembly
   directives and source language stable.
3. Make CPU-specific parsing, sizing, and encoding explicit and testable,
   without scattering CPU conditionals through the shared assembler pipeline.
4. Preserve 6809/Stargate binary compatibility while introducing the new
   abstraction.
5. Build a reliable regression suite around CPU selection, directives,
   instruction sizing, emitted bytes, and Stargate ROM comparisons.
6. Make the codebase easier for AI agents and human contributors to navigate.

## Open technical debt

- Track migration from bincode 1.x ([RUSTSEC-2025-0141](https://rustsec.org/advisories/RUSTSEC-2025-0141))
  and review the transitive `paste` dependency in the sibling crates.
  The disk AST cache and binary metadata have independent format versions.
  Review both when changing bincode. The AST cache is disposable. Preserve
  metadata compatibility according to the [artifact format](ARTIFACT_FORMAT.md).
- Check the Stargate version requirement before preparing a release. See the
  [release checklist](RELEASING.md).

## Repository and crate structure

Gazm and the reusable support crates are currently separate Cargo workspaces:

```text
development/gazm-next/      assembler product and CLI
development/crates/    shared CPU, source, symbol, evaluation, and parser crates
development/stargate/  binary-accuracy integration fixture
```

This separation is intentional for now. The sibling crates are used by more
than Gazm (including other local projects), so they should not be moved into
the Gazm repository until their ownership and API boundaries are clearer.

### Current guidance

- Keep reusable CPU/emulator and assembler-infrastructure code in
  `development/crates`.
- Keep Gazm-specific orchestration, CLI behavior, and product decisions in
  `development/gazm-next`.
- Treat changes in `development/crates` as changes to a shared library surface;
  check its workspace and downstream users before reorganizing APIs.
- The Lisp/compiler project `development/clad` has its own workspace and a
  local `unraveler` fork; do not assume it uses the same parser crate as Gazm.

## Validation commands

From `development/gazm-next`:

```sh
cargo check --workspace
cargo test -p gazm
cargo clippy -p gazm --all-targets
cargo build -p gazm
(cd ../stargate && "$OLDPWD/target/debug/gazm" build && shasum -c roms.sha1)
```

`cargo clippy` must pass clean: the crate denies warnings (`#![deny(warnings)]`
in `lib.rs`/`main.rs`), with `clippy::result_large_err` deliberately allowed —
`GResult<T>` returns the rich `GazmErrorKind` by value (largest variant well
over clippy's 128-byte threshold) because it carries user-facing diagnostic
payloads. Prefer boxing the kind only if that becomes a measured hot path.

The Stargate check covers all 13 ROMs. With the Defender and Robotron siblings present, `scripts/check-williams.sh` builds and verifies both projects.

### Tempest 2000 (local validation)

Use a trusted, unpacked January 26 1994 source archive, the Jaguar PC SDK
1994 INC directory and a reference cartridge image. Run from the workspace
root. All fixture changes and generated binaries live in a temporary directory.

```sh
cargo build --release -p gazm --bin gazm
python3 scripts/check-t2k.py "$T2K_SOURCE" "$JAGUAR_INC" "$T2K_ROM"
```

Add `--baseline /path/to/older/gazm --runs 100` to validate both executables
and compare fresh-process check and build times. Use `--gazm` to select
another current executable. See [performance measurements](CHECK_PERFORMANCE.md#tempest-2000).

The script adapts macro syntax and symbol spellings, applies the cartridge
link addresses, and compiles YAK.S, VIDINIT.S, the YAKGPU.S loader and all
nine GPU programs. It compares the stored sections and GPU records against
the ROM and checks any trailing NOP omitted by the original longword packer.
The archive lacks DIGITS.S and OBJ2D.DAT. The validator skips those spans
(160 and 5,648 bytes) and verifies 117,210 bytes. This is a partial cartridge
check. No game, SDK or ROM files are required on public CI.

## Known architectural risk

The assembler is partway through a CPU abstraction refactor. The shared
frontend and assembler pipeline should own language-independent behavior;
each CPU backend should own instruction parsing, sizing, encoding, and CPU
state such as direct-page handling. Avoid adding more enum-based dispatch or
temporary `todo!()` bridges without a focused test and an explicit reason.
