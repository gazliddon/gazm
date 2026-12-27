---
short: "Load A from the operand"
---

## LDAA · 6800

Load A from the operand.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Read a field four bytes into the record at X.

```asm
    ldaa 4,x
    anda #$0f
    rts
```
