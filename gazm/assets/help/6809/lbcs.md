---
short: "Branch if carry set"
---

## LBCS · 6809

Branch if carry set. The signed 16-bit offset is relative to the next instruction. Equivalent to `lblo`.

Tests `C = 1`. All condition codes are unchanged.

Return 1 in B if unsigned A < 10, otherwise return 0.

```asm
    cmpa #10
    lbcs .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
