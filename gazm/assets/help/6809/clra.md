---
short: "Write zero to A"
---

## CLRA · 6809

Write zero to A.

`Z` is set. `N`, `V` and `C` clear.

Zero-extend B to a 16-bit value in D.

```asm
    ldb #$e0
    clra    ; D = $00E0
    rts
```
