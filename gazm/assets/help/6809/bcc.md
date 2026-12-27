---
short: "Branch if carry clear"
---

## BCC · 6809

Branch if carry clear. The signed 8-bit offset is relative to the next instruction. Equivalent to `bhs`.

Tests `C = 0`. All condition codes are unchanged.

Return 1 in B if unsigned A ≥ 10, otherwise return 0.

```asm
    cmpa #10
    bcc .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
