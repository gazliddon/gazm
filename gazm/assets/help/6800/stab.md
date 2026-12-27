---
short: "Write B to memory without changing the register"
---

## STAB · 6800

Write B to memory without changing the register.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Write B to a buffer and advance X.

```asm
    stab 0,x
    inx
    rts
```
