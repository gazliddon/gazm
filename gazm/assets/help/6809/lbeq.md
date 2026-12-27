---
short: "Branch if equal"
---

## LBEQ · 6809

Branch if equal. The signed 16-bit offset is relative to the next instruction.

Tests `Z = 1`. All condition codes are unchanged.

Return 1 in B if A equals 10, otherwise return 0.

```asm
    cmpa #10
    lbeq .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
