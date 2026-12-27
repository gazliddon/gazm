---
short: "Branch if lower (unsigned)"
---

## LBLO · 6809

Branch if lower (unsigned). The signed 16-bit offset is relative to the next instruction. Equivalent to `lbcs`.

Tests `C = 1`. All condition codes are unchanged.

Return 1 in B if unsigned A < 10, otherwise return 0.

```asm
    cmpa #10
    lblo .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
