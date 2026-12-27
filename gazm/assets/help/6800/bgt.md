---
short: "Take a short branch when `Z = 0 and N = V`"
---

## BGT · 6800

Take a short branch when `Z = 0 and N = V`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if signed A > B.

```asm
    cba
    bgt .advance
    rts
.advance:
    inx
    rts
```
