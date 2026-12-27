---
short: "Add the operand to D and keep the sum in D"
---

## ADDD · 6809

Add the operand to D and keep the sum in D.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks unsigned carry. `H` is unchanged.

Advance by 16 and saturate on unsigned overflow.

```asm
    addd #16
    bcc .done
    ldd #$ffff
.done:
    rts
```
