---
short: "Branch if carry is set (C = 1, unsigned < after comparison)"
---

## LBLO · 6809

Branch if carry is set (C = 1, unsigned < after comparison). The 16-bit signed displacement is relative to the next instruction. Equivalent to `lbcs`.

```asm
    lblo target
```
