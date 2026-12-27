---
short: "Test B without changing it"
---

## TSTB · 6800

Test B without changing it.

`N` copies bit 7. `Z` is set for zero. Both `V` and `C` clear.

Branch on a negative byte. Return 1 in B for a negative value.

```asm
    tstb
    bmi .negative
    clrb
    rts
.negative:
    ldab #1
    rts
```
