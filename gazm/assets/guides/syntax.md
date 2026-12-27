## Gazm source basics

For 6809 and 6800 projects, use `equ` for a constant and `rmb` for uninitialised space. `fcb` emits bytes and `fdb` emits big-endian words. A RAM reservation does not initialise the machine at boot.

```asm
    org $9800
count:  rmb 1

    org $f000
;;; Clear count, then return to the caller.
clear_count:
    clr count
    rts
```

Use `#` for an immediate value, `$` for hexadecimal and `%` for binary. Dot-prefixed labels such as `.loop` belong to the preceding global label. Put consecutive `;;;` lines immediately above a definition to document it.

Run `gazm explain indexed` for addressing examples and `gazm explain testing` for test blocks.
