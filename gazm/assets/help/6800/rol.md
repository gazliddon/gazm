---
short: "Rotate the addressed byte left one bit"
---

## ROL · 6800

Rotate the addressed byte left one bit. The old carry enters bit 0.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Double a big-endian word at X.

```asm
    asl 1,x
    rol 0,x
    rts
```
