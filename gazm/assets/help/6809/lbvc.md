---
short: "Branch if overflow clear"
---

## LBVC · 6809

Branch if overflow clear. The signed 16-bit offset is relative to the next instruction.

Tests `V = 0`. All condition codes are unchanged.

Return 1 in B if the signed sum fits in A, otherwise return 0.

```asm
    adda #1
    lbvc .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
