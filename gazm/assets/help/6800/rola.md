---
short: "Rotate A left one bit"
---

## ROLA · 6800

Rotate A left one bit. The old carry enters bit 0.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Double a word held in A (high byte) and B (low byte).

```asm
    aslb
    rola
    staa 0,x    ; Store the high byte
    stab 1,x
    rts
```
