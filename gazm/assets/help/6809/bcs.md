---
short: "Branch if carry set"
---

## BCS · 6809

Branch if carry set. The signed 8-bit offset is relative to the next instruction. Equivalent to `blo`.

Tests `C = 1`. All condition codes are unchanged.

Return 1 in B if unsigned A < 10, otherwise return 0.

```asm
    cmpa #10
    bcs .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
