---
short: "Exclusive OR the operand with accumulator A and keep the result in A"
---

## EORA · 6800

Exclusive OR the operand with accumulator A and keep the result in A.

`N` indicates a negative byte. `Z` indicates zero. `V` clears and `C` stays unchanged.

Toggle the low bit of a byte in RAM.

```asm
    ldaa 0,x
    eora #$01
    staa 0,x
    rts
```
