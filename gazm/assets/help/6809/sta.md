---
short: "Store the 8-bit value in A at the destination address"
---

## STA · 6809

Store the 8-bit value in A at the destination address.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Fill four bytes at X with A and advance the pointer.

```asm
    ldb #4
.loop:
    sta ,x+
    decb
    bne .loop
    rts
```
