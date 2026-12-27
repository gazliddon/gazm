---
short: "Invert every bit in B"
---

## COMB · 6809

Invert every bit in B.

`N` copies the sign bit. `Z` is set for zero. `V` clears and `C` is set.

Invert a four-bit selection mask.

```asm
    ldb #$05
    comb
    andb #$0f    ; B = $0A
    rts
```
