---
short: "Exclusive OR the operand with accumulator B and keep the result in B"
---

## EORB · 6800

Exclusive OR the operand with accumulator B and keep the result in B.

`N` indicates a negative byte. `Z` indicates zero. `V` clears and `C` stays unchanged.

Toggle the low bit of a byte in RAM.

```asm
    ldab 0,x
    eorb #$01
    stab 0,x
    rts
```
