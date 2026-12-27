---
short: "Subtract the operand from B and keep the difference in B"
---

## SUBB · 6809

Subtract the operand from B and keep the difference in B.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow. `H` is undefined.

Subtract 10 without letting an unsigned count wrap below zero.

```asm
    subb #10
    bcc .done
    clrb
.done:
    rts
```
