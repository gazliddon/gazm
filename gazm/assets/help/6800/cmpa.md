---
short: "Set flags for A minus the byte operand, preserving both values"
---

## CMPA · 6800

Set flags for A minus the byte operand, preserving both values.

`N` is bit 7 of the difference. `Z` marks equality. `V` marks signed overflow and `C` marks unsigned borrow.

Advance X only when its first byte matches A.

```asm
    cmpa 0,x
    bne .done
    inx
.done:
    rts
```
