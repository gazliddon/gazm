---
short: "Load the 16-bit operand into Y"
---

## LDY · 6809

Load the 16-bit operand into Y. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Read a pointer from X and fetch the byte it points to.

```asm
    ldy ,x
    lda ,y
    rts
```
