---
short: "Shift the addressed byte right one bit"
---

## LSR · 6809

Shift the addressed byte right one bit. Bit 7 becomes zero.

`N` clears. `Z` is set for zero. `C` receives old bit 0. `V` is preserved.

Halve an unsigned big-endian word at X.

```asm
    lsr ,x
    ror 1,x
    rts
```
