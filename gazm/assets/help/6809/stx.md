---
short: "Store the 16-bit value in X at the destination address"
---

## STX · 6809

Store the 16-bit value in X at the destination address. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Append X to a word buffer at Y.

```asm
    stx ,y++
    rts
```
