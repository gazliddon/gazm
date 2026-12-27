---
short: "Add the byte operand and carry to B"
---

## ADCB · 6800

Add the byte operand and carry to B.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` signals carry out of bit 7 and `H` carry out of bit 3.

Add a word at X with B holding the high byte.

```asm
    adda 1,x
    adcb 0,x
    rts
```
