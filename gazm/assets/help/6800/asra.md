---
short: "Shift A right one bit"
---

## ASRA · 6800

Shift A right one bit. Bit 7 retains the sign.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is the new N XOR C.

Halve a signed word with A high and B low.

```asm
    asra
    rorb
    staa 0,x    ; Store the high byte
    stab 1,x
    rts
```
