---
short: "Shift A right one bit"
---

## ASRA · 6809

Shift A right one bit. Bit 7 retains the sign.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is preserved. `H` is undefined.

Halve signed D.

```asm
    asra
    rorb
    rts
```
