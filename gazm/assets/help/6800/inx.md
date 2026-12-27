---
short: "Increment X by one"
---

## INX · 6800

Increment X by one.

Only `Z` changes. It is set when X reaches zero.

Clear four bytes and advance X past them.

```asm
    ldab #4
.loop:
    clr 0,x
    inx
    decb
    bne .loop
    rts
```
