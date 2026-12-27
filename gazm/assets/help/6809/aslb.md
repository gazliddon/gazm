---
short: "Shift B left one bit"
---

## ASLB · 6809

Shift B left one bit. Bit 0 becomes zero. Same encoding as `lslb`.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C. `H` is undefined.

Double the word in D. Carry links the two halves.

```asm
    aslb
    rola
    rts
```
