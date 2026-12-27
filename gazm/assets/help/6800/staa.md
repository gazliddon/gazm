---
short: "Write A to memory without changing the register"
---

## STAA · 6800

Write A to memory without changing the register.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Save the low nibble in a record at X.

```asm
    anda #$0f
    staa 2,x
    rts
```
