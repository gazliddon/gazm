---
short: "Take a short branch when `C = 1`"
---

## BCS · 6800

Take a short branch when `C = 1`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if unsigned A < B.

```asm
    cba
    bcs .advance
    rts
.advance:
    inx
    rts
```
