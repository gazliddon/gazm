---
short: "Write zero to the addressed byte"
---

## CLR · 6800

Write zero to the addressed byte.

Sets `Z` and clears `N`, `V` and `C`. `H` and `I` are unchanged.

Clear a two-byte field at X.

```asm
    clr 0,x
    clr 1,x
    rts
```
