---
short: "Take a short branch when `N = 1`"
---

## BMI · 6800

Take a short branch when `N = 1`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if A is negative.

```asm
    tsta
    bmi .advance
    rts
.advance:
    inx
    rts
```
