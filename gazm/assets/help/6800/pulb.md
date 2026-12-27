---
short: "Increment SP and load B from the stack"
---

## PULB · 6800

Increment SP and load B from the stack.

All condition codes are unchanged.

Preserve the accumulator across a temporary calculation.

```asm
    pshb
    incb
    stab $2000
    pulb
    rts
```
