---
short: "Branch if carry is clear (C = 0, unsigned \u2265 after comparison)"
---

## LBHS · 6809

Branch if carry is clear (C = 0, unsigned ≥ after comparison). The 16-bit signed displacement is relative to the next instruction. Equivalent to `lbcc`.

```asm
    lbhs target
```
