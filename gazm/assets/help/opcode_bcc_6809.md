---
short: "Branch if carry is clear (C = 0, unsigned \u2265 after comparison)"
---

## BCC · 6809

Branch if carry is clear (C = 0, unsigned ≥ after comparison). The 8-bit signed displacement is relative to the next instruction. Equivalent to `bhs`.

```asm
    bcc target
```
