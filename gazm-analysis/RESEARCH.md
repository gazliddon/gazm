# Gazm research plan

1. Separate reusable models from the instruction decoder. Test control flow, memory references and table hypotheses with synthetic addresses above 64 KiB. Adapt the current NMOS 6502 analysis to the models.
2. Resolve optional project records from records.toml. Test parallel arrays and contiguous structures against the same field reader, including invalid indices and overflow.
3. Expose routine_summary, memory_usage, infer_tables, inspect_record, trace_record and trace_writes over MCP. Keep live sampling in the VICE adapter. Distinguish baseline image bytes from RAM and observations from hypotheses.
4. Surface outstanding notebook questions and enable verified renames. Keep generated output reproducible. Bind previews to inputs and reject stale proposals.
5. Document a reusable Codex skill, CPU and platform notes, and a Dropzone profile. Validate in the installed server, exercise live inspection and retain replayable tests.

Scope for this pass covers the existing 6502 decoder and PAL VICE. A second decoder, machine emulator or graphics detector requires a separate adapter. Use a C64 sprite format check on known project data as a first platform example. Never interpret a game-specific index or field in the generic code.
