# Working on Signal Run

This is a game for the Williams Stargate board. Start at `src/main.gazm`.
Read [the editing loop](docs/agents.md) and the relevant section of
[the memory map](docs/machine.md) or [6809 techniques](docs/6809.md).

Use `gazm explain frame` for a routine, `gazm explain watchdog` for hardware and `gazm explain testing` for test syntax.
Run `gazm test paddle --trace` after a movement edit. Finish with `gazm test`, `gazm test --target sound` and, in a trusted checkout, `gazm test --machine`.
Report any skipped checks. Keep generated ROMs out of version control.

For tasks or pooled objects, read [the runtime contracts](docs/runtime.md). Run `(cd tests/runtime && gazm test)` after library edits. The game and the library demo have separate assembly roots.

Read `gazm explain tasker`, `gazm explain objects`, `gazm explain raster` and `gazm explain colours` from the project root before extending the renderer. In a trusted checkout run `(cd tests/raster && gazm test && gazm test --machine)` after scene, sprite, palette or IRQ edits.
