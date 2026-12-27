---
short: "Branch if greater than or equal (signed)"
---

## BGE · 6809

Branch if greater than or equal (signed). The signed 8-bit offset is relative to the next instruction.

Tests `N = V`. All condition codes are unchanged.

Return 1 in B if signed A ≥ 10, otherwise return 0.

```asm
    cmpa #10
    bge .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
