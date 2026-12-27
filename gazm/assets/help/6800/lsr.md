---
short: "Shift the addressed byte right one bit"
---

## LSR · 6800

Shift the addressed byte right one bit. Bit 7 becomes zero.

`N` clears. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve an unsigned big-endian word at X.

```asm
    lsr 0,x
    ror 1,x
    rts
```
