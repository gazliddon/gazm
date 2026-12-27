---
short: "Rotate the addressed byte right one bit"
---

## ROR · 6809

Rotate the addressed byte right one bit. The old carry enters bit 7.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is preserved.

Halve an unsigned big-endian word at X.

```asm
    lsr ,x
    ror 1,x
    rts
```
