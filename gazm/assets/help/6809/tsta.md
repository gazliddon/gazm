---
short: "Test A without changing it"
---

## TSTA · 6809

Test A without changing it.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Branch on a negative byte. Return 1 in B for a negative value.

```asm
    tsta
    bmi .negative
    clrb
    rts
.negative:
    ldb #1
    rts
```
