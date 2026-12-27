---
short: "Add B to A"
---

## ABA · 6800

Add B to A. B is preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks unsigned carry. `H` is the carry from bit 3 to bit 4.

Add two byte counts.

```asm
    ldaa #12
    ldab #8
    aba    ; A = 20
    rts
```
