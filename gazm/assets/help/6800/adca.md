---
short: "Add the byte operand and carry to A"
---

## ADCA · 6800

Add the byte operand and carry to A.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` signals carry out of bit 7 and `H` carry out of bit 3.

Add a word at X with A holding the high byte.

```asm
    addb 1,x
    adca 0,x
    rts
```
