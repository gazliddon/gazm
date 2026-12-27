---
short: "Compare Y with the operand"
---

## CMPY · 6809

Compare Y with the operand. The flags describe Y minus the operand. Both values are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Set A to 1 if Y is at the end address, or 0 otherwise.

```asm
    cmpy #$2000
    beq .end
    clra
    rts
.end:
    lda #1
    rts
```
