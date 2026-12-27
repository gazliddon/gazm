---
short: "Store the 16-bit value in S at the destination address"
---

## STS · 6809

Store the 16-bit value in S at the destination address. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Save the current stack pointer in a two-byte slot, then restore it.

```asm
    sts $2000
    lds $2000
    rts
```
