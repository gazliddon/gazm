---
short: "Branch if less than or equal (signed)"
---

## LBLE · 6809

Branch if less than or equal (signed). The signed 16-bit offset is relative to the next instruction.

Tests `Z = 1 or N ≠ V`. All condition codes are unchanged.

Return 1 in B if signed A ≤ 10, otherwise return 0.

```asm
    cmpa #10
    lble .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
