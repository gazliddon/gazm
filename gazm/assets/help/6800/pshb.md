---
short: "Store B at SP and decrement SP"
---

## PSHB · 6800

Store B at SP and decrement SP.

All condition codes are unchanged.

Preserve the accumulator across a temporary calculation.

```asm
    pshb
    incb
    stab $2000
    pulb
    rts
```
