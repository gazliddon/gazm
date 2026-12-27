---
short: "Add the operand to A and keep the sum in A"
---

## ADDA · 6809

Add the operand to A and keep the sum in A.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks unsigned carry. `H` records carry from bit 3 into bit 4.

Advance by 16 and saturate on unsigned overflow.

```asm
    adda #16
    bcc .done
    lda #$ff
.done:
    rts
```
