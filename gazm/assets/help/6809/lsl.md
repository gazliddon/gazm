---
short: "Shift the addressed byte left one bit"
---

## LSL · 6809

Shift the addressed byte left one bit. Bit 0 becomes zero. Same encoding as `asl`.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C. `H` is undefined.

Double a big-endian word at X.

```asm
    lsl 1,x
    rol ,x
    rts
```
