---
short: "Subtract one from A"
---

## DECA · 6800

Subtract one from A.

`N` copies the sign bit. `Z` is set for zero. `V` is set only for `$80` → `$7F`. Carry is preserved.

Walk through eight bytes, clearing each one.

```asm
    ldaa #8
.loop:
    clr 0,x
    inx
    deca
    bne .loop
    rts
```

An initial count of zero gives 256 iterations.
