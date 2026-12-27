---
short: "Store the 16-bit value in Y at the destination address"
---

## STY · 6809

Store the 16-bit value in Y at the destination address. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Append Y to a word buffer at X.

```asm
    sty ,x++
    rts
```
