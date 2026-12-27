---
short: "Take a short branch when `Z = 1`"
---

## BEQ · 6800

Take a short branch when `Z = 1`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if A equals B.

```asm
    cba
    beq .advance
    rts
.advance:
    inx
    rts
```
