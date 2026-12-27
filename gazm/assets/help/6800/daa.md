---
short: "Correct A after adding two packed BCD bytes"
---

## DAA · 6800

Correct A after adding two packed BCD bytes. Run immediately after the addition.

Uses `H` and `C`. `N` copies the sign bit. `Z` is set for zero. `C` indicates decimal carry. `V` is undefined.

Add packed BCD 58 and 65. The result is 23 with carry set.

```asm
    ldaa #$58
    adda #$65
    daa
    rts
```
