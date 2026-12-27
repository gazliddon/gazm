---
short: "Load B from the operand"
---

## LDAB · 6800

Load B from the operand.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Use B as a loop counter to clear eight bytes.

```asm
    ldab #8
.loop:
    clr 0,x
    inx
    decb
    bne .loop
    rts
```
