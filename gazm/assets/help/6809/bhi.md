---
short: "Branch if higher (unsigned)"
---

## BHI · 6809

Branch if higher (unsigned). The signed 8-bit offset is relative to the next instruction.

Tests `C = 0 and Z = 0`. All condition codes are unchanged.

Return 1 in B if unsigned A > 10, otherwise return 0.

```asm
    cmpa #10
    bhi .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
