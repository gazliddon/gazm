---
short: "Branch if less than (signed)"
---

## BLT · 6809

Branch if less than (signed). The signed 8-bit offset is relative to the next instruction.

Tests `N ≠ V`. All condition codes are unchanged.

Return 1 in B if signed A < 10, otherwise return 0.

```asm
    cmpa #10
    blt .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
