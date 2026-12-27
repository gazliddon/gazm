---
short: "Branch if carry is set (C = 1, unsigned < after comparison)"
---

## BCS · 6809

Branch if carry is set (C = 1, unsigned < after comparison). The 8-bit signed displacement is relative to the next instruction. Equivalent to `blo`.

```asm
    bcs target
```
