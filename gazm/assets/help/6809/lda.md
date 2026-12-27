---
short: "Load the 8-bit operand into A"
---

## LDA · 6809

Load the 8-bit operand into A.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Copy the next byte from the source at X to the destination at Y.

```asm
    lda ,x+
    sta ,y+
    rts
```
