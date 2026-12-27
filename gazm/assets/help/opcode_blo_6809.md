---
short: "Branch if carry is set (C = 1, unsigned < after comparison)"
---

## BLO · 6809

Branch if carry is set (C = 1, unsigned < after comparison). The 8-bit signed displacement is relative to the next instruction. Equivalent to `bcs`.

```asm
    blo target
```
