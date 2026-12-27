---
short: "Compare B with the operand"
---

## CMPB · 6809

Compare B with the operand. The flags describe B minus the operand. Both values are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow. `H` is undefined.

Clamp unsigned B to a maximum of 99.

```asm
    cmpb #99
    bls .done
    ldb #99
.done:
    rts
```
