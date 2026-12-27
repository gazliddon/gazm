---
short: "Branch if unequal"
---

## BNE · 6809

Branch if unequal. The signed 8-bit offset is relative to the next instruction.

Tests `Z = 0`. All condition codes are unchanged.

Count down four iterations. The branch uses Z from DECA.

```asm
    lda #4
.loop:
    deca
    bne .loop
    rts
```
