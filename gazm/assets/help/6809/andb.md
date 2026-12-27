---
short: "Keep only the bits selected by the mask in B"
---

## ANDB · 6809

Keep only the bits selected by the mask in B.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Extract the low nibble.

```asm
    ldb #$a5
    andb #$0f    ; B = $05
    rts
```
