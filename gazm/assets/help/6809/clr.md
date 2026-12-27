---
short: "Write zero to the addressed byte"
---

## CLR · 6809

Write zero to the addressed byte.

`Z` is set. `N`, `V` and `C` clear.

Clear four bytes at X.

```asm
    ldb #4
.loop:
    clr ,x+
    decb
    bne .loop
    rts
```
