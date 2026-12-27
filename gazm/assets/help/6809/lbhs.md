---
short: "Branch if higher or same (unsigned)"
---

## LBHS · 6809

Branch if higher or same (unsigned). The signed 16-bit offset is relative to the next instruction. Equivalent to `lbcc`.

Tests `C = 0`. All condition codes are unchanged.

Return 1 in B if unsigned A ≥ 10, otherwise return 0.

```asm
    cmpa #10
    lbhs .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
