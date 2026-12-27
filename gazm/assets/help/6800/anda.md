---
short: "AND the operand with accumulator A and keep the result in A"
---

## ANDA · 6800

AND the operand with accumulator A and keep the result in A.

`N` indicates a negative byte. `Z` indicates zero. `V` clears and `C` stays unchanged.

Clear the upper four bits of a byte in RAM.

```asm
    ldaa 0,x
    anda #$0f
    staa 0,x
    rts
```
