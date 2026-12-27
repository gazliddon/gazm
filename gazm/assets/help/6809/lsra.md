---
short: "Shift A right one bit"
---

## LSRA · 6809

Shift A right one bit. Bit 7 becomes zero.

`N` clears. `Z` is set for zero. `C` receives old bit 0. `V` is preserved.

Halve unsigned D.

```asm
    lsra
    rorb
    rts
```
