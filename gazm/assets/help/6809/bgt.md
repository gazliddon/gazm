---
short: "Branch if greater than (signed)"
---

## BGT · 6809

Branch if greater than (signed). The signed 8-bit offset is relative to the next instruction.

Tests `Z = 0 and N = V`. All condition codes are unchanged.

Return 1 in B if signed A > 10, otherwise return 0.

```asm
    cmpa #10
    bgt .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
