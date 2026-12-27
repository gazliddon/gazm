---
short: "Add the byte operand to A"
---

## ADDA · 6800

Add the byte operand to A.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` signals carry out of bit 7 and `H` carry out of bit 3.

Increase the byte at X by three.

```asm
    ldaa 0,x
    adda #3
    staa 0,x
    rts
```
