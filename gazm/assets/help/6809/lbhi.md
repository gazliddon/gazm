---
short: "Branch if higher (unsigned)"
---

## LBHI · 6809

Branch if higher (unsigned). The signed 16-bit offset is relative to the next instruction.

Tests `C = 0 and Z = 0`. All condition codes are unchanged.

Return 1 in B if unsigned A > 10, otherwise return 0.

```asm
    cmpa #10
    lbhi .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
