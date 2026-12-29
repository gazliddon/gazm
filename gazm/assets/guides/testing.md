## Isolated tests

Put blocks in `tests/*.test.gazm`. They are separate from the game source. An unnamed or main target uses that directory. Other targets use `tests/<target>/*.test.gazm`. Select one with `--target`. A target named main is the default.

```asm
test "paddle moves up" {
    set @s, stack_top
    set paddle_y, 116
    set port_b, up_mask
    call move
    assert paddle_y == 114
    assert preserved x,y,u,s
    assert cycles <= 40
    assert writes_only paddle_y
}
```

Run `gazm test --list`, `gazm test paddle --trace` or `gazm test --failed --json`. Names match by substring. Exit codes are 0 for success, 1 for a failed test and 2 for a command or setup error. Failure names are stored under `build/`. A trace includes up to 4096 steps.

* Each case gets a fresh flat 64 KiB image with zeroed registers except S or SP, which defaults to $BFFF. Use `set @s, stack_top` to select the caller's stack pointer. No interrupts, peripherals or banking are simulated. Seed input ports like RAM.
* Use decimal, $hex, %binary or a symbol as a value. A bare destination means one byte at that address. Use `@a`, `@x` etc. for registers. Write one statement per line, with inputs first and at most one call.
* An assembly-only test can check `assert word reset_vector == reset`. Use `set word head, first_object` to seed a pointer. Words are big-endian and wrap at $FFFF. Comparisons support ==, !=, <, <=, > and >=.
* Calls must return to the synthetic caller within 100000 instructions. Cycles include the return and exclude the simulated call. Stack use measures extra depth beyond the two-byte return address. `assert preserved x,s` compares final values with caller values.
* `assert writes_only screen..work_ram,stack_base..stack_top` permits writes in two half-open ranges. Use `..=` for an inclusive end or `writes_only none` to forbid writes. Actual stores count even when a byte is restored. Setup and the synthetic return address are excluded.

Only run `gazm test --machine` in a trusted project. It builds the project and runs `sh tests/play.sh` with the default target's symbol file in GAZM_TEST_SYMBOLS. The script's exit status determines success. No shell script runs during ordinary routine tests.

## Machine scenarios

With the WMS Stargate runner and MAME installed, try a short custom run in a trusted project.

```sh
gazm test --machine --frames 20 --input up@10..15 --expect paddle_y=106@20 --snapshot 20 --json
```

`--frames` replaces the default gameplay test with a scenario starting on the first game tick. Repeat any of these options. Frame numbers start at 1 and extend through the requested frame count.

- `--input up@10..15` presses Up after tick 10 and releases it after tick 15. The game sees it on ticks 11 through 15. This runner supports `up` and `down`.
- `--expect paddle_y=106@20` reads a byte at a global symbol on tick 20. Values are decimal from 0 to 255.
- `--snapshot 20` writes `build/snap/frame-0020.png`, replacing an earlier capture for that tick. JSON includes the paths captured during this run and a command to replay it.

For a custom runner, read the file named by `GAZM_TEST_SCENARIO` when set. Its first line is `frames N`, followed by zero or more `input CONTROL START END`, `expect SYMBOL BYTE FRAME` and `snapshot FRAME` lines. Print `SNAP path` for each capture. Finish with `PASS frames=N` and exit successfully only after completing all requested checks. Without the variable, run the project's usual smoke test.

## Profiling a routine

Run `gazm test draw --profile` to rank instructions by total cycles in each matching test. The text report shows the twelve most expensive instruction addresses. Add `--json` to get every address, visit count, total cycles, minimum and maximum cost per visit, and available source locations. Profiles count all completed instructions even when the optional trace fills up.

Use `assert cycles <= 640` after a call to enforce a budget for that input. Check the busiest paths separately. The isolated 6809 and 6800 emulators measure CPU cycles in flat memory. They do not model video contention, interrupts or the rest of the machine.

To see costs on opcode hover, select one exact test name in gazm.toml.

```toml
[lsp]
profile-test = "draw"
```

After successful assembly the editor runs that routine test against the current source buffers, reading the test from disk. A failed test produces a warning on the first line of the main source. Remove the setting to disable profiling. The editor never invokes the machine runner.

Treat hints as candidates to measure. Before switching to direct addressing on the 6809, verify DP for every caller. Check the final layout after shortening a branch and verify register preservation after changing a stack mask. Rerun the same test to compare the cycle totals.
