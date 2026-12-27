---
short: "Branch if lower or equal (unsigned)"
---

## LBLS · 6809

Branch if lower or equal (unsigned). The signed 16-bit offset is relative to the next instruction.

Tests `C = 1 or Z = 1`. All condition codes are unchanged.

Return 1 in B if unsigned A ≤ 10, otherwise return 0.

```asm
    cmpa #10
    lbls .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
