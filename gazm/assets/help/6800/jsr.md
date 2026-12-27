---
short: "Push the address of the next instruction and jump to the routine"
---

## JSR · 6800

Push the address of the next instruction and jump to the routine.

All condition codes are unchanged.

Call a helper with a byte argument in B.

```asm
    ldab #$f1
    jsr .mask
    rts
.mask:
    andb #$0f
    rts
```
