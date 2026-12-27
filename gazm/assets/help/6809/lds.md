---
short: "Load the 16-bit operand into S"
---

## LDS · 6809

Load the 16-bit operand into S. The high byte comes first in memory.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Start a descending stack below `$4000`. The first byte goes to `$3FFF`.

```asm
    lds #$4000
    pshs a
    puls a
```

Set the stack pointer at startup, before calling subroutines.
