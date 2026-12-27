---
short: "Branch if carry clear"
---

## LBCC · 6809

Branch if carry clear. The signed 16-bit offset is relative to the next instruction. Equivalent to `lbhs`.

Tests `C = 0`. All condition codes are unchanged.

Return 1 in B if unsigned A ≥ 10, otherwise return 0.

```asm
    cmpa #10
    lbcc .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
