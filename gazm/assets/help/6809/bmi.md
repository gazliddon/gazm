---
short: "Branch if minus"
---

## BMI · 6809

Branch if minus. The signed 8-bit offset is relative to the next instruction.

Tests `N = 1`. All condition codes are unchanged.

Return 1 in B if A is negative, otherwise return 0.

```asm
    tsta
    bmi .yes
    clrb
    rts
.yes:
    ldb #1
    rts
```
