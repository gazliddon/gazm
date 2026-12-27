---
short: "Take a short branch when `C = 0`"
---

## BCC · 6800

Take a short branch when `C = 0`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if unsigned A ≥ B.

```asm
    cba
    bcc .advance
    rts
.advance:
    inx
    rts
```
