---
short: "Shift B right one bit"
---

## ASRB · 6809

Shift B right one bit. Bit 7 retains the sign.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is preserved. `H` is undefined.

Halve −3, rounding down to −2.

```asm
    ldb #$fd
    asrb    ; B = $fe
    rts
```
