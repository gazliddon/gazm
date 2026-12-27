---
short: "Take a short branch when `C = 0 and Z = 0`"
---

## BHI · 6800

Take a short branch when `C = 0 and Z = 0`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if unsigned A > B.

```asm
    cba
    bhi .advance
    rts
.advance:
    inx
    rts
```
