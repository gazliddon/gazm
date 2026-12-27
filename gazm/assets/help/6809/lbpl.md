---
short: "Branch if plus"
---

## LBPL · 6809

Branch if plus. The signed 16-bit offset is relative to the next instruction.

Tests `N = 0`. All condition codes are unchanged.

Return 1 in B if A is zero or positive, otherwise return 0.

```asm
    tsta
    lbpl .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
