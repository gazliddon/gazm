---
short: "Invert every bit in the addressed byte"
---

## COM · 6809

Invert every bit in the addressed byte.

`N` copies the sign bit. `Z` is set for zero. `V` clears and `C` is set.

Invert the next two bytes at X.

```asm
    com ,x+
    com ,x+
    rts
```
