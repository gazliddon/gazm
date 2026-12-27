---
short: "Push the address of the next instruction and jump to the routine"
---

## JSR · 6809

Push the address of the next instruction and jump to the routine.

All condition codes are unchanged.

Call a helper twice to multiply A by four.

```asm
    jsr .double
    jsr .double
    rts
.double:
    asla
    rts
```
