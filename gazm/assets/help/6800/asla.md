---
short: "Shift A left one bit"
---

## ASLA · 6800

Shift A left one bit. Bit 0 becomes zero.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Double a word held in B (high byte) and A (low byte).

```asm
    asla
    rolb
    rts
```
