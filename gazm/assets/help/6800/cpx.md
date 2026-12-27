---
short: "Compare X with the operand"
---

## CPX · 6800

Compare X with the operand. The flags describe X minus the operand. Both values are preserved.

`Z` tests full 16-bit equality. `N` and `V` use only the high-byte subtraction. Carry is preserved.

Set A to 1 if X is at the end address, or 0 otherwise.

```asm
    cpx #$2000
    beq .end
    clra
    rts
.end:
    ldaa #1
    rts
```
