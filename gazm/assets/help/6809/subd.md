---
short: "Subtract the operand from D and keep the difference in D"
---

## SUBD · 6809

Subtract the operand from D and keep the difference in D.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Subtract 10 without letting an unsigned count wrap below zero.

```asm
    subd #10
    bcc .done
    ldd #0
.done:
    rts
```
