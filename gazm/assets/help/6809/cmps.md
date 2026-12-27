---
short: "Compare S with the operand"
---

## CMPS · 6809

Compare S with the operand. The flags describe S minus the operand. Both values are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Set A to 1 if S is at the end address, or 0 otherwise.

```asm
    cmps #$2000
    beq .end
    clra
    rts
.end:
    lda #1
    rts
```
