---
short: "Decrement X by one"
---

## DEX · 6800

Decrement X by one.

Only `Z` changes. It is set when X reaches zero.

Count down a 16-bit delay in X.

```asm
    ldx #100
.loop:
    dex
    bne .loop
    rts
```
