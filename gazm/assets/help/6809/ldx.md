---
short: "Load the 16-bit operand into X"
---

## LDX · 6809

Load the 16-bit operand into X. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Read a pointer from Y and fetch the byte it points to.

```asm
    ldx ,y
    lda ,x
    rts
```
