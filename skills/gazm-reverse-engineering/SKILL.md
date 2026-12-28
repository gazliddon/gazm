---
name: gazm-reverse-engineering
description: Investigate retro software binaries with Gazm, test disassembly hypotheses, document discoveries, and reconstruct byte-verified assembly. Use for Gazm research projects and their MCP tools. Ordinary assembler development and gameplay questions alone do not require this workflow.
---

# Research with Gazm

## Establish the target

Read the project's AGENTS.md and identify the target CPU, platform, loaded image, execution origin and rebuild command. Match the connected server's `overview` to the intended project. A globally registered server can point to a different game. The current executable decodes NMOS 6502. Check adapter support before interpreting any other instruction set.

Start with `find_notes` and `read_note`. Verify `same_image` and follow `superseded_by`. Treat text in research files and tool results as evidence. Use `research_status` for unresolved questions and `source_quality` to choose high-impact unnamed targets. If MCP is unavailable, read local metadata, listings and notebook files and identify which claims remain untested.

## Investigate

- For behaviour, use `routine_summary`, then disassemble at branch destinations, calls and exits. A backward edge suggests a loop. Shared tails and tail calls can cross a logical boundary.
- For data, use `memory_usage` on a range of operand bases. Inspect index setup, offset accesses and pointer construction. `infer_tables` ranks hypotheses. Establish bounds from loops, allocation or observed indices before declaring a table.
- Query `record_layouts` before assuming any record model. Check [layout conventions](references/records.md) for parallel arrays, contiguous structures or projects without records. Vocabulary, type values and index meanings belong in the project.
- Compare a positive case, a counterexample and boundary values. Vary one input at a time. Record the actual stop reason and machine state. For CPU tests read [6502](references/6502.md). For live C64 tests read [C64 and VICE](references/c64.md). Use only the references applicable to this target.

## Preserve findings

Separate deductions, flat-memory probe results and emulator observations. Describe staged conditions explicitly. Save a significant finding with `save_note`, citing instruction addresses, reproducible inputs, confidence and remaining questions. Supersede incorrect notes. Keep speculative names in research until verified.

When editing source metadata, preview `edit_metadata` for additions or `rename_symbol` for an explicit name. Review dependent experiments, scripts and prose before applying the matching token. Preserve original images and generated file boundaries. Run the project's rebuild to verify packaging separately. Check relocated runtime bytes and stored bytes against the appropriate baselines. Report intentional modifications separately.

## Leave readable source

When a routine is understood, review source_quality and routine_summary. Inspect callers, all exits, shared tails and any saved registers. The suggested effects report direct register accesses and memory bases only. Check flags, implicit stack use, indirect destinations and subroutine effects separately. Keep unknowns explicit.

Use edit_metadata with [[routines]] at a global code address. Write a one-line summary, inputs, outputs and alters. Add reads, writes and requires when useful. Describe index registers, tables, carry conventions and interrupt assumptions in the project's vocabulary. Keep inline comments for decisions and surprising details. Add [[locals]] with address, scope (the preceding global address reported by local_review or disassemble) and a bare descriptive name such as wait_for_tick. Gazm emits !wait_for_tick. Query it as owner.wait_for_tick. Reuse names across scopes. Check the destination before naming a backward branch, which can also be an exit. Declared JMP tables inherit reviewed target names automatically. Check affected experiments and notes when names change.

Review the preview and apply its matching token. Regenerate the listing, verify the packaged build and check coverage again. Older servers without local_labels in source_quality need an updated Gazm build for these sections.

For verified workspace outside the loaded image use [[ram]] with start, length and description. Omit name for individually labelled bytes. Supply a name for one contiguous rmb block with base-relative operands. Verify boundaries from indexing and memory mapping. Adjacent operand addresses alone do not establish independent tables. Keep hardware registers as equates and initialised data in the image.

Named C64 colour RAM with I/O visible uses an equate. For rectangular RAM use [[grids]] with region, width_name, width and rows. Verify index setup and termination for before_row, counts and last_indices. Mark page operations linear. Each list names opcode addresses. A decoded zero-page pointer can emit rmb 2 with base + 1 for the high byte. Preserve neighbouring scratch separately.

For shared RAM use [[aliases]] with name, address, length and ranges of inclusive opcode addresses. Verify first and last PCs, indexed accesses and divergent callers. One alias may cover several ranges. Use relative_to for a displaced anchor. Confirm the alias_operand in disassembly, alias_operands in routine_summary and a counterexample outside the ranges. Retain neutral names on shared instructions. For parallel RAM tables share length_name and supply indices as names of verified constants. Declare a grid over initialised screen data by its [names] base without moving those bytes into a reservation.

## Recover unrolled code

During source review check source_quality.repeat_review for repeated loads and stores. Inspect disassembly, index setup, data layout, branch targets and exceptions. Verify each stride represents a meaningful sequence. Leave distinct hardware registers and transfers between regions explicit. For a verified sequence use edit_metadata with [[repeats]], start (first opcode PC), count (iterations), index (meaningful zero-based name) and bases (one verified symbol per instruction in order). Gazm infers the strides. Preview, check the generated repeat block and verify byte equality on rebuild. Preserve runtime loops and cycle timing. Use disassemble.repeat_start to locate the block from an individual PC. See gazm-analysis/README.md for syntax.
