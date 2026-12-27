---
short: "Load the 16-bit operand into U"
---

## LDU · 6809

Load the 16-bit operand into U. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Read a pointer from X and fetch the byte it points to.

```asm
    ldu ,x
    lda ,u
    rts
```
