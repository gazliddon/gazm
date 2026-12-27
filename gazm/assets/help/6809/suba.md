---
short: "Subtract the operand from A and keep the difference in A"
---

## SUBA · 6809

Subtract the operand from A and keep the difference in A.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow. `H` is undefined.

Subtract 10 without letting an unsigned count wrap below zero.

```asm
    suba #10
    bcc .done
    clra
.done:
    rts
```
