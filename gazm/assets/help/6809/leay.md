---
short: "Put the effective address in Y"
---

## LEAY · 6809

Put the effective address in Y. A plain indexed operand does not read the data at that address.

Only `Z` changes. It is set if the new address is zero.

Use Y as a 16-bit loop counter.

```asm
    ldy #32
.loop:
    clr ,x+
    leay -1,y
    bne .loop
    rts
```
