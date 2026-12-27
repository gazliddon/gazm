---
short: "Add one to the addressed byte"
---

## INC · 6800

Add one to the addressed byte.

`N` copies the sign bit. `Z` is set for zero. `V` is set only for `$7F` → `$80`. Carry is preserved.

Increment a big-endian counter at X, propagating the wrap.

```asm
    inc 1,x
    bne .done
    inc 0,x
.done:
    rts
```
