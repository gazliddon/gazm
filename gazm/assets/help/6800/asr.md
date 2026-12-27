---
short: "Shift the addressed byte right one bit"
---

## ASR · 6800

Shift the addressed byte right one bit. Bit 7 retains the sign.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve a signed big-endian word at X.

```asm
    asr 0,x
    ror 1,x
    rts
```
