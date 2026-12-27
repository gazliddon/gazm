---
short: "Shift B right one bit"
---

## LSRB · 6800

Shift B right one bit. Bit 7 becomes zero.

`N` clears. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve a positive word with B high and A low.

```asm
    lsrb
    rora
    rts
```
