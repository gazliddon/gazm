---
short: "Take a short branch when `C = 1 or Z = 1`"
---

## BLS · 6800

Take a short branch when `C = 1 or Z = 1`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if unsigned A ≤ B.

```asm
    cba
    bls .advance
    rts
.advance:
    inx
    rts
```
