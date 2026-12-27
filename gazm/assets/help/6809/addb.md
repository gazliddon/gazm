---
short: "Add the operand to B and keep the sum in B"
---

## ADDB · 6809

Add the operand to B and keep the sum in B.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks unsigned carry. `H` records carry from bit 3 into bit 4.

Advance by 16 and saturate on unsigned overflow.

```asm
    addb #16
    bcc .done
    ldb #$ff
.done:
    rts
```
