---
short: "Compare X with the operand"
---

## CMPX · 6809

Compare X with the operand. The flags describe X minus the operand. Both values are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Set A to 1 if X is at the end address, or 0 otherwise.

```asm
    cmpx #$2000
    beq .end
    clra
    rts
.end:
    lda #1
    rts
```
