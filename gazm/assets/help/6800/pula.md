---
short: "Increment SP and load A from the stack"
---

## PULA · 6800

Increment SP and load A from the stack.

All condition codes are unchanged.

Preserve the accumulator across a temporary calculation.

```asm
    psha
    inca
    staa $2000
    pula
    rts
```
