---
short: "Keep only the bits selected by the mask in A"
---

## ANDA · 6809

Keep only the bits selected by the mask in A.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Extract the low nibble.

```asm
    lda #$a5
    anda #$0f    ; A = $05
    rts
```
