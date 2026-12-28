# Signal Run

Catch the amber pulses with the cyan paddle. Use player one's **Up** and **Down** controls. A catch lights a lamp. A miss clears the streak. Fill all eight lamps, then the next catch starts a new row.

From the folder containing `gazm.toml`, run

```sh
gazm build
mame stargate -rompath roms -window
```

The game starts automatically. MAME warns about mismatched checksums because these are original homebrew images. Use the project-local ROM path. Keep your existing ROMs separate. No commercial game files are needed.

The example targets MAME's Stargate driver. The sound CPU idles silently and the two decoder images are placeholders. **Do not burn this set for a real board.**

Run `gazm test` for the 6809 routines and `gazm test --target sound` for the sound image. In a trusted project run `gazm test --machine` for a headless gameplay test on a POSIX shell with Gazm and MAME on PATH. Tested with MAME 0.289. See [the machine overview](docs/machine.md), [6809 techniques](docs/6809.md) and [the editing workflow](docs/agents.md).

For a screenshot of the first catch, run `gazm test --machine --frames 122 --expect score=1@122 --snapshot 122`. Open `build/snap/frame-0122.png` and look for the first green lamp.

For delayed actions and reusable object lists, see the [optional 6809 library](docs/runtime.md) or run `gazm explain runtime`. The standalone examples live in `tests/runtime/`.

## Orbital Lights

The [raster demo](docs/raster.md) is a separate project. It combines the
[tasker](docs/tasker.md), [objects](docs/objects.md) and [colour cycling](docs/colours.md).
In a trusted checkout run `(cd tests/raster && gazm test && gazm test --machine)`.
Hold Up in MAME to simulate overload. From this directory, use `gazm explain runtime`
for the library index.
