---
short: "Correct A after adding two packed BCD bytes"
---

## DAA · 6809

Correct A after adding two packed BCD bytes. Run immediately after the addition.

Uses `H` and `C`. `N` copies the sign bit. `Z` is set for zero. `C` indicates decimal carry. `V` is undefined.

Add decimal 45 and 38 in packed BCD.

```asm
    lda #$45
    adda #$38
    daa    ; A = $83
    rts
```
