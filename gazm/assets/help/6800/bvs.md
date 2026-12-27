---
short: "Take a short branch when `V = 1`"
---

## BVS · 6800

Take a short branch when `V = 1`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if the signed sum overflows A.

```asm
    adda #1
    bvs .advance
    rts
.advance:
    inx
    rts
```
