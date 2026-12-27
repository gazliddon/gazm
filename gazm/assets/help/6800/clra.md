---
short: "Write zero to A"
---

## CLRA · 6800

Write zero to A.

Sets `Z` and clears `N`, `V` and `C`. `H` and `I` are unchanged.

Clear a count and save it to RAM.

```asm
    clra
    staa $2000
    rts
```
