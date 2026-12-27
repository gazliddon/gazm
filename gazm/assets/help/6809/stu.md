---
short: "Store the 16-bit value in U at the destination address"
---

## STU · 6809

Store the 16-bit value in U at the destination address. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Append U to a word buffer at X.

```asm
    stu ,x++
    rts
```
