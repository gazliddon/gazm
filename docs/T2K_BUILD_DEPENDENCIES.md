# Building the T2K GPU pack with Gazm 0.13.0

Run `gazm build` once from a clean checkout. Each JRISC producer writes a binary with `writebin`. The 68000 consumer waits for those writes and packs the binaries in the order of its assembly source. Independent producers can run in parallel.

## Configure the consumer

Add this table alongside the nine producer targets. Each name in `depends-on` identifies a target. The filenames in the macro calls must match the producers' output paths. The assembly excerpt shows the first two records.

```toml
[[targets]]
name = "cart"
project-file = "cart.s"
cpu = "Cpu68000"
mem-size = 16777216
madmac-compat = true
depends-on = ["llama", "goat", "antelope", "camel", "xcamel", "stoat", "ox", "horse", "donky"]
```

```asm
    org $81a526
macro gpu_program(filename) {
    dc.l $f03000,filesize(filename)
    incbin filename,0,filesize(filename) & ~3
}

fastvector:
    gpu_program "llama.bin"
xvector:
    gpu_program "goat.bin"
```

## Record layout

Each header contains two big-endian longwords, the GPU load address and the full byte count. For a 2,690-byte program the first record stores 2,690 in the header and copies 2,688 payload bytes. The mask rounds down to a whole number of longwords. Verify that any discarded bytes are exactly the trailing JRISC NOP `$E400` before applying this project-specific rule. Plain `incbin` copies the entire file.

[filesize](../gazm/assets/guides/filesize.md) uses the same file lookup as `incbin` and reads the size again on subsequent builds. Quote filenames passed as macro arguments.

## Build and check behaviour

Gazm rejects duplicate target names, unknown dependencies and cycles before starting the graph. A failed producer blocks its consumers even when an old binary exists. TOML order controls reporting. See the [target dependency guide](../gazm/assets/guides/depends-on.md).

`gazm check` writes no project binaries. It reads generated files already on disk, which may be missing or stale. Run `gazm build` first on a clean checkout and after editing any producer.

## Verification

The local 0.13.0 check built nine JRISC programs, compared each with its standalone binary, and compared the combined pack with an independent reference. A build, check and second build all retained these results.

| Label or boundary | Address |
| --- | --- |
| fastvector | `$81A526` |
| xvector | `$81AFAE` |
| Exclusive end | `$82008A` |

The 23,396-byte comparison covers the GPU records only. It does not verify the entire cartridge. The source used explicit immediate markers on MOVEI and distinguished the OX RAM symbol `z_limit` from the `z_max` register alias.

Run `cargo test -p gazm --test build_inputs` for the [synthetic regression tests](../gazm/tests/build_inputs.rs), which require no T2K files.
