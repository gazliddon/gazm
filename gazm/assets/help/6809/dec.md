---
short: "Subtract one from the addressed byte"
---

## DEC · 6809

Subtract one from the addressed byte.

`N` copies the sign bit. `Z` is set for zero. `V` is set only for `$80` → `$7F`. Carry is preserved.

Count down a nonzero timer at X. Return 1 in A on expiry.

```asm
    clra
    dec ,x
    bne .done
    inca
.done:
    rts
```
