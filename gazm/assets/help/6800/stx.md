---
short: "Write X to memory without changing the register"
---

## STX · 6800

Write X to memory without changing the register. The high byte occupies the lower address.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Save X before using it as a counter.

```asm
    stx $2000
    ldx #8
.loop:
    dex
    bne .loop
    ldx $2000
    rts
```
