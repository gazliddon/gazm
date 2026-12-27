---
short: "Toggle each bit selected by the mask in B"
---

## EORB · 6809

Toggle each bit selected by the mask in B.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Flip bit 7.

```asm
    ldb #$a5
    eorb #$80    ; B = $25
    rts
```
