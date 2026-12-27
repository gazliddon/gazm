---
short: "Rotate the addressed byte right one bit"
---

## ROR · 6800

Rotate the addressed byte right one bit. The old carry enters bit 7.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve an unsigned big-endian word at X.

```asm
    lsr 0,x
    ror 1,x
    rts
```
