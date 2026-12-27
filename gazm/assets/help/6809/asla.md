---
short: "Shift A left one bit"
---

## ASLA · 6809

Shift A left one bit. Bit 0 becomes zero. Same encoding as `lsla`.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C. `H` is undefined.

Double a byte.

```asm
    lda #$21
    asla    ; A = $42
    rts
```
