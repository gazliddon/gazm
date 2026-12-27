---
short: "Take a short branch when `V = 0`"
---

## BVC · 6800

Take a short branch when `V = 0`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if the signed sum fits in A.

```asm
    adda #1
    bvc .advance
    rts
.advance:
    inx
    rts
```
