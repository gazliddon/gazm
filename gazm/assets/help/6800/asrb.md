---
short: "Shift B right one bit"
---

## ASRB · 6800

Shift B right one bit. Bit 7 retains the sign.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve a signed word with B high and A low.

```asm
    asrb
    rora
    rts
```
