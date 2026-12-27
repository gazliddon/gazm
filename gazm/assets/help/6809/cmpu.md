---
short: "Compare U with the operand"
---

## CMPU · 6809

Compare U with the operand. The flags describe U minus the operand. Both values are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Set A to 1 if U is at the end address, or 0 otherwise.

```asm
    cmpu #$2000
    beq .end
    clra
    rts
.end:
    lda #1
    rts
```
