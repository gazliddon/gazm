---
short: "Load the 16-bit operand into D"
---

## LDD · 6809

Load the 16-bit operand into D. The high byte comes first in memory. A holds the high byte and B the low byte.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Move a word from X to Y and advance both pointers.

```asm
    ldd ,x++
    std ,y++
    rts
```
