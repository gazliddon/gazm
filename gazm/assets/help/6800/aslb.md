---
short: "Shift B left one bit"
---

## ASLB · 6800

Shift B left one bit. Bit 0 becomes zero.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Double a word held in A (high byte) and B (low byte).

```asm
    aslb
    rola
    staa 0,x    ; Store the high byte
    stab 1,x
    rts
```
