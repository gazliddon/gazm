---
short: "Store the 16-bit value in D at the destination address"
---

## STD · 6809

Store the 16-bit value in D at the destination address. The high byte comes first in memory. A holds the high byte and B the low byte.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Append D to a word buffer at X.

```asm
    std ,x++
    rts
```
