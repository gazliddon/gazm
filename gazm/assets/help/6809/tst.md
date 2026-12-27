---
short: "Test the addressed byte without changing it"
---

## TST · 6809

Test the addressed byte without changing it.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Branch on a negative byte. Return 1 in B for a negative value.

```asm
    tst ,x
    bmi .negative
    clrb
    rts
.negative:
    ldb #1
    rts
```
