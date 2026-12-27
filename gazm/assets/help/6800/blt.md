---
short: "Take a short branch when N \u2260 V"
---

## BLT · 6800

Take a short branch when `N ≠ V`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if signed A < B.

```asm
    cba
    blt .advance
    rts
.advance:
    inx
    rts
```
