---
short: "Branch if unequal"
---

## LBNE · 6809

Branch if unequal. The signed 16-bit offset is relative to the next instruction.

Tests `Z = 0`. All condition codes are unchanged.

Count down four iterations. The branch uses Z from DECA.

```asm
    lda #4
.loop:
    deca
    lbne .loop
    rts
```
