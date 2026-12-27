---
short: "Write SP to memory without changing the register"
---

## STS · 6800

Write SP to memory without changing the register. The high byte occupies the lower address.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Snapshot the current stack pointer for inspection.

```asm
    sts $2000
    rts
```
