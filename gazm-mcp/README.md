# Gazm MCP

Build with `cargo build --release --locked` here. Configure a local stdio client to launch the absolute path of target/release/gazm-mcp with two arguments, a project directory containing game.bin and project.toml, then its hexadecimal base address. For Codex use the following command with your own project path.

```sh
codex mcp add gazm-dropzone -- "$PWD/target/release/gazm-mcp" /path/to/Dropzone 0820
```

Run `cargo test --locked` for the stdio integration test. Use `codex mcp remove gazm-dropzone` to unregister it. The server runs locally without a network listener or model API key. Content returned to the agent can enter that agent's context.

Start with overview and find_notes. Use read_note to inspect evidence and open questions, symbols to locate names, disassemble for consecutive instructions, xrefs for exact operand references, memory for pre-entry bytes and slot_candidates for indexed field hypotheses. Probe executes the project's code as 6502 instructions in temporary RAM. Supply hex strings for addresses, decimal byte values for register and memory inputs. The stop address is exclusive. No VIC, CIA, banking or ROM is simulated. Check the returned stop reason.

Use save_note to write research. It creates notes/<slug>.md with a hash of game.bin, origin, confidence, automatically decoded instruction evidence, reproduction steps and open questions. Slugs take lowercase ASCII letters, digits and hyphens. Use a new slug with supersedes to correct a note. Files under 32 KiB with valid slugs are searchable. An image match does not guarantee a conclusion is true. All labels remain under project control. No GUI process is required. Changes saved to project.toml become visible on the next query.

## Live C64 analysis on Apple Silicon

Install VICE with `brew install vice`. Tested with x64sc 3.11. Keep the binary monitor on 127.0.0.1 port 6502. It grants control of the emulator. One persistent client can attach at a time. Launch uses PAL and silent ReSID. Capture entry.vsf with vice_launch(image="disk", save_entry=true) from the project copy original.d64. This replaces the snapshot after checking PC and game.bin. A new vice_launch() uses that snapshot by default. Use vice_restore() to discard the current run and return to entry. For a direct Dropzone.prg boot use image="rebuilt", stop_at_entry=true.

vice_state, vice_memory, vice_compare and vice_screen pause for inspection. vice_joystick queues input. vice_until runs to a temporary execution breakpoint or read/write watchpoint. Check its outcome. Use vice_control to step, resume or disconnect. Disconnect leaves the process alive. Close VICE before launching a different image.

## Batch research tools

`probe_batch` runs up to 1,024 cases against one project snapshot. Each case starts with fresh RAM. Only failures appear under results unless details is true. All cases require the exclusive stop PC. An optional expected array checks the watched bytes in order. Optional registers can check a, x, y, p, carry, steps and cycles. Both probe tools accept decimal indices in addresses such as object_flags[21]. X or Y in brackets uses the initial register and stays fixed throughout the probe. Enable trace for up to 128 executed instruction addresses, labels and cycle costs. Flat RAM excludes interrupts, banking and VIC delays.

```json
{"cases":[{"id":"load","probe":{"start":"0820","stop":"0822","watch":["02"],"trace":true},"expected":[0],"registers":{"a":42,"cycles":2}}],"details":true}
```

The example assumes LDA #42 at $0820 and a zero byte at $02. Use source_quality with an optional limit to rank referenced automatic labels and see how many names, comments, constants and tables have been added. The report counts labels by spelling and reference count. It cannot judge the correctness of a name.

## Editing project metadata

Pass a TOML string as fragment to edit_metadata. Supported additions are [names], [[tables]], [[comments]] and [[constants]]. Existing keys and analysed instruction boundaries are protected. The server analyses the proposal, recreates incbin chunks from the original image and uses a temporary Gazm target to verify a byte-for-byte rebuild. Build the workspace gazm binary in debug mode or set GAZM_BIN to its absolute path before starting the server.

Inspect the preview. To commit the same additions pass the identical fragment and the returned apply_token. Any change to the origin, image, existing config or fragment invalidates the preview. Only project.toml is replaced. Run the project rebuild separately for published listings, graphics, loaders and packaging. No build script from the project is executed by this tool.

## Replaying VICE experiments

Store a UTF-8 file under experiments/ with a simple name such as landing.toml. Call vice_experiment with {"slug":"landing"} to validate the plan. Review its contents as data. Repeat with the run_token to launch a fresh PAL x64sc on a separate local monitor port. The server restores entry.vsf, checks every game.bin byte at the configured origin and closes that instance on completion or error. The token covers the plan, snapshot, configuration, image and origin. Existing interactive sessions are left alone.

```toml
name = "Observe one object"
[[step]]
id = "before"
capture = ["humans_inside"]

[[step]]
id = "landing"
until = "land_android"
timeout_ms = 10000
capture = ["object_flags[Y]", "object_link[Y]"]
delta_from = "before"
delta = {humans_inside=0}
```

Use symbols and setup steps appropriate to your project. A step optionally runs until an execute address or runs for run_ms wall-clock milliseconds. It then applies and verifies set byte writes to underlying RAM, queues an optional joystick triple [port,bits,frames], captures bytes and checks expect and delta. Use a separate step at the same PC to inspect values before writing. A delta compares against the same captured key at an earlier step. For a stable object index across steps use a decimal index. X and Y refer to each stop's registers. The first failed assertion or missed breakpoint stops the sequence and returns preceding observations. Up to 128 steps, 64 fields per step, 20 seconds per breakpoint and a 90-second budget checked between steps. Use only trusted local emulator snapshots.

## Cross-project research

The reusable code is in `gazm-analysis/src/research.rs`. The 6502 adapter creates a graph lazily for each image and configuration. See [the plan](../gazm-analysis/RESEARCH.md) and [Codex skill](../skills/gazm-reverse-engineering/SKILL.md).

| Tool | Input and interpretation |
|---|---|
| routine_summary | `address` selects a decoded instruction. Follow up to 4,096 instructions, excluding called bodies. Use count and offset for operand groups. Each group shows the first 12 sites. |
| memory_usage | `address` and optional byte `length` select operand bases. Page by offset in groups of 64. Indexed and indirect accesses need effective address checks. |
| infer_tables | Offset pages of 32 ranked indexed bases. Spacing and example sites suggest boundaries. |
| record_layouts | List optional project layouts. See [records.toml examples](../skills/gazm-reverse-engineering/references/records.md). |
| inspect_record | `record` and decimal `index` read the image, or use `live=true` to pause VICE and read underlying RAM. |
| trace_record | `record`, `index`, `until` and optional `samples` sample RAM on execute hits in VICE. |
| trace_writes | `address` and optional `samples` capture write stops, registers and RAM before and after. |
| c64_sprite_preview | `address` and optional `multicolor` decode an aligned block from game.bin. |
| research_status | Offset pages of 16 current notebook question sections. Review for answers in later notes. |
| rename_symbol | `old` and `new` preview an explicit [names] rename. Repeat with apply_token. Saved TOML experiment references block the rename. Check external scripts, comments and record field names manually. |

Both live traces accept 1–16 samples, default four. Each hit has a 1.5 second timeout. Inspect stop outcomes and resume VICE afterwards. To run a project-provided smoke fixture on a disposable private port set GAZM_LIVE_TEST to its absolute JSON path and run `cargo test --locked record_monitor -- --ignored --nocapture` from gazm-mcp.

The rebuilt launch uses rebuilt.prg by default. Set `rebuilt = "MyGame.prg"` in the project's optional c64.toml to select a different local filename. The snapshot and original disk paths remain entry.vsf and original.d64.

### Decoded record views

Optional [record views](../skills/gazm-reverse-engineering/references/records.md) combine fields into packed decimal numbers or text. record_layouts lists the definitions. inspect_record and every trace_record sample return decoded values alongside raw bytes. Layouts without views keep their existing byte fields and return an empty decoded object. The Rust decoder is in gazm_analysis::research and has no CPU or character set assumptions.
