---
short: "Write zero to B"
---

## CLRB · 6809

Write zero to B.

`Z` is set. `N`, `V` and `C` clear.

Multiply unsigned A by 256 to make a word in D.

```asm
    lda #3
    clrb    ; D = $0300
    rts
```
