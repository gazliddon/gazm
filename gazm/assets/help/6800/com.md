---
short: "Invert every bit in the addressed byte"
---

## COM · 6800

Invert every bit in the addressed byte.

`N` copies the sign bit. `Z` is set for zero. `V` clears and `C` is set.

Invert both bytes of a two-byte mask at X.

```asm
    com 0,x
    com 1,x
    rts
```
