---
short: "Rotate A right one bit"
---

## RORA · 6800

Rotate A right one bit. The old carry enters bit 7.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve a positive word with B high and A low.

```asm
    lsrb
    rora
    rts
```
