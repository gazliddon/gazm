---
short: "Branch if overflow set"
---

## LBVS · 6809

Branch if overflow set. The signed 16-bit offset is relative to the next instruction.

Tests `V = 1`. All condition codes are unchanged.

Return 1 in B if the signed sum overflows A, otherwise return 0.

```asm
    adda #1
    lbvs .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
