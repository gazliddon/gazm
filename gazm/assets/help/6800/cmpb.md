---
short: "Set flags for B minus the byte operand, preserving both values"
---

## CMPB · 6800

Set flags for B minus the byte operand, preserving both values.

`N` is bit 7 of the difference. `Z` marks equality. `V` marks signed overflow and `C` marks unsigned borrow.

Advance X only when its first byte matches B.

```asm
    cmpb 0,x
    bne .done
    inx
.done:
    rts
```
