---
short: "AND the operand with accumulator B and keep the result in B"
---

## ANDB · 6800

AND the operand with accumulator B and keep the result in B.

`N` indicates a negative byte. `Z` indicates zero. `V` clears and `C` stays unchanged.

Clear the upper four bits of a byte in RAM.

```asm
    ldab 0,x
    andb #$0f
    stab 0,x
    rts
```
