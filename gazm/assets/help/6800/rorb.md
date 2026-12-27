---
short: "Rotate B right one bit"
---

## RORB · 6800

Rotate B right one bit. The old carry enters bit 7.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve a 16-bit unsigned value with A high and B low.

```asm
    lsra
    rorb
    staa 0,x    ; Store the high byte
    stab 1,x
    rts
```
