---
short: "Shift B right one bit"
---

## LSRB · 6809

Shift B right one bit. Bit 7 becomes zero.

`N` clears. `Z` is set for zero. `C` receives old bit 0. `V` is preserved.

Divide an unsigned byte by two.

```asm
    ldb #$fe
    lsrb    ; B = $7f
    rts
```
