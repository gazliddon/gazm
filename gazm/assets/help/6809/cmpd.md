---
short: "Compare D with the operand"
---

## CMPD · 6809

Compare D with the operand. The flags describe D minus the operand. Both values are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Set A to 1 if D is at the end address, or 0 otherwise.

```asm
    cmpd #$2000
    beq .end
    clra
    rts
.end:
    lda #1
    rts
```
