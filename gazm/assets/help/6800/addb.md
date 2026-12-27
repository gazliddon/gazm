---
short: "Add the byte operand to B"
---

## ADDB · 6800

Add the byte operand to B.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` signals carry out of bit 7 and `H` carry out of bit 3.

Increase the byte at X by three.

```asm
    ldab 0,x
    addb #3
    stab 0,x
    rts
```
