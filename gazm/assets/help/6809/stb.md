---
short: "Store the 8-bit value in B at the destination address"
---

## STB · 6809

Store the 8-bit value in B at the destination address.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Fill four bytes at X with B and advance the pointer.

```asm
    lda #4
.loop:
    stb ,x+
    deca
    bne .loop
    rts
```
