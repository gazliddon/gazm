---
short: "Take a short branch when `N = 0`"
---

## BPL · 6800

Take a short branch when `N = 0`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if A is zero or positive.

```asm
    tsta
    bpl .advance
    rts
.advance:
    inx
    rts
```
