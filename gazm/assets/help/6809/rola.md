---
short: "Rotate A left one bit"
---

## ROLA · 6809

Rotate A left one bit. The old carry enters bit 0.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Double the word in D. Carry links the two halves.

```asm
    aslb
    rola
    rts
```
