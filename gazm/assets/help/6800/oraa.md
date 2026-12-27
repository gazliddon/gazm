---
short: "OR the operand with accumulator A and keep the result in A"
---

## ORAA · 6800

OR the operand with accumulator A and keep the result in A.

`N` indicates a negative byte. `Z` indicates zero. `V` clears and `C` stays unchanged.

Set the high bit of a byte in RAM.

```asm
    ldaa 0,x
    oraa #$80
    staa 0,x
    rts
```
