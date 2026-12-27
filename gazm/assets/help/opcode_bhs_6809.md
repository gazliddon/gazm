---
short: "Branch if carry is clear (C = 0, unsigned \u2265 after comparison)"
---

## BHS · 6809

Branch if carry is clear (C = 0, unsigned ≥ after comparison). The 8-bit signed displacement is relative to the next instruction. Equivalent to `bcc`.

```asm
    bhs target
```
