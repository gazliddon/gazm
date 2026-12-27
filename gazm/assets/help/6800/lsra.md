---
short: "Shift A right one bit"
---

## LSRA · 6800

Shift A right one bit. Bit 7 becomes zero.

`N` clears. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve a 16-bit unsigned value with A high and B low.

```asm
    lsra
    rorb
    staa 0,x    ; Store the high byte
    stab 1,x
    rts
```
