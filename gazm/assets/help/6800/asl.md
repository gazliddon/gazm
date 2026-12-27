---
short: "Shift the addressed byte left one bit"
---

## ASL · 6800

Shift the addressed byte left one bit. Bit 0 becomes zero.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Double a big-endian word at X.

```asm
    asl 1,x
    rol 0,x
    rts
```
