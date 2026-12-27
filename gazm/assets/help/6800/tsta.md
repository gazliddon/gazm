---
short: "Test A without changing it"
---

## TSTA · 6800

Test A without changing it.

`N` copies bit 7. `Z` is set for zero. Both `V` and `C` clear.

Branch on a negative byte. Return 1 in B for a negative value.

```asm
    tsta
    bmi .negative
    clrb
    rts
.negative:
    ldab #1
    rts
```
