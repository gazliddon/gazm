---
short: "Rotate B left one bit"
---

## ROLB · 6800

Rotate B left one bit. The old carry enters bit 0.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Double a word held in B (high byte) and A (low byte).

```asm
    asla
    rolb
    rts
```
