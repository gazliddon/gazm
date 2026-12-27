---
short: "Branch if equal"
---

## BEQ · 6809

Branch if equal. The signed 8-bit offset is relative to the next instruction.

Tests `Z = 1`. All condition codes are unchanged.

Return 1 in B if A equals 10, otherwise return 0.

```asm
    cmpa #10
    beq .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
