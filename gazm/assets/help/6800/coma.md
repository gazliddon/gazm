---
short: "Invert every bit in A"
---

## COMA · 6800

Invert every bit in A.

`N` copies the sign bit. `Z` is set for zero. `V` clears and `C` is set.

Invert a four-bit selection mask.

```asm
    ldaa #$05
    coma
    anda #$0f    ; A = $0A
    rts
```
