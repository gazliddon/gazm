---
short: "Multiply unsigned A by unsigned B"
---

## MUL · 6809

Multiply unsigned A by unsigned B. D holds the 16-bit product.

`Z` is set for a zero product. `C` copies bit 7 of the product. `N` and `V` stay unchanged.

Multiply a row index by a 40-byte stride.

```asm
    lda #6
    ldb #40
    mul    ; D = 240
    rts
```
