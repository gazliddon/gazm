---
short: "Load the 8-bit operand into B"
---

## LDB · 6809

Load the 8-bit operand into B.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Copy the next byte from the source at X to the destination at Y.

```asm
    ldb ,x+
    stb ,y+
    rts
```
