---
short: "Toggle each bit selected by the mask in A"
---

## EORA · 6809

Toggle each bit selected by the mask in A.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Flip bit 7.

```asm
    lda #$a5
    eora #$80    ; A = $25
    rts
```
