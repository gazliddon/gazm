---
short: "Take a short branch when `Z = 0`"
---

## BNE · 6800

Take a short branch when `Z = 0`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Count down from eight. DEX sets Z when X reaches zero.

```asm
    ldx #8
.loop:
    dex
    bne .loop
    rts
```
