---
short: "Compare A with the operand"
---

## CMPA · 6809

Compare A with the operand. The flags describe A minus the operand. Both values are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow. `H` is undefined.

Clamp unsigned A to a maximum of 99.

```asm
    cmpa #99
    bls .done
    lda #99
.done:
    rts
```
