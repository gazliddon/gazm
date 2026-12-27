---
short: "OR the operand with accumulator B and keep the result in B"
---

## ORAB · 6800

OR the operand with accumulator B and keep the result in B.

`N` indicates a negative byte. `Z` indicates zero. `V` clears and `C` stays unchanged.

Set the high bit of a byte in RAM.

```asm
    ldab 0,x
    orab #$80
    stab 0,x
    rts
```
