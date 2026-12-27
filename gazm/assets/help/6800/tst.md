---
short: "Test the addressed byte without changing it"
---

## TST · 6800

Test the addressed byte without changing it.

`N` copies bit 7. `Z` is set for zero. Both `V` and `C` clear.

Branch on a negative byte. Return 1 in B for a negative value.

```asm
    tst 0,x
    bmi .negative
    clrb
    rts
.negative:
    ldab #1
    rts
```
