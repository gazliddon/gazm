---
short: "Store A at SP and decrement SP"
---

## PSHA · 6800

Store A at SP and decrement SP.

All condition codes are unchanged.

Preserve the accumulator across a temporary calculation.

```asm
    psha
    inca
    staa $2000
    pula
    rts
```
