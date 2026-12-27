---
short: "Add one to B"
---

## INCB · 6800

Add one to B.

`N` copies the sign bit. `Z` is set for zero. `V` is set only for `$7F` → `$80`. Carry is preserved.

Count up from zero until the accumulator reaches eight.

```asm
    clrb
.loop:
    incb
    cmpb #8
    bne .loop
    rts
```
