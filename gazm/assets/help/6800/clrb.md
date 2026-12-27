---
short: "Write zero to B"
---

## CLRB · 6800

Write zero to B.

Sets `Z` and clears `N`, `V` and `C`. `H` and `I` are unchanged.

Clear B and add an unsigned byte to it.

```asm
    clrb
    addb 0,x
    rts
```
