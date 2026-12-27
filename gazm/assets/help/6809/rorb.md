---
short: "Rotate B right one bit"
---

## RORB · 6809

Rotate B right one bit. The old carry enters bit 7.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is preserved.

Halve unsigned D.

```asm
    lsra
    rorb
    rts
```
