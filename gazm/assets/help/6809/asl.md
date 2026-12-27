---
short: "Shift the addressed byte left one bit"
---

## ASL · 6809

Shift the addressed byte left one bit. Bit 0 becomes zero. Same encoding as `lsl`.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C. `H` is undefined.

Double a big-endian word at X.

```asm
    asl 1,x
    rol ,x
    rts
```
