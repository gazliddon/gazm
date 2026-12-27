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
* An assembly-only test can check `assert word reset_vector == reset`. Words are big-endian. Comparisons support ==, !=, <, <=, > and >=.
* Calls must return to the synthetic caller within 100000 instructions. Cycles include the return and exclude the simulated call. Stack use measures extra depth beyond the two-byte return address. `assert preserved x,s` compares final values with caller values.
* `assert writes_only screen..work_ram,stack_base..stack_top` permits writes in two half-open ranges. Use `..=` for an inclusive end or `writes_only none` to forbid writes. Actual stores count even when a byte is restored. Setup and the synthetic return address are excluded.

Only run `gazm test --machine` in a trusted project. It builds the project and runs `sh tests/play.sh` with the default target's symbol file in GAZM_TEST_SYMBOLS. The script's exit status determines success. No shell script runs during ordinary routine tests.
