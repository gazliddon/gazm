---
short: "Take a short branch when `N = V`"
---

## BGE · 6800

Take a short branch when `N = V`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if signed A ≥ B.

```asm
    cba
    bge .advance
    rts
.advance:
    inx
    rts
```
