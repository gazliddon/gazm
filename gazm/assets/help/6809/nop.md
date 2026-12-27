---
short: "Advance to the next instruction without changing any data register"
---

## NOP · 6809

Advance to the next instruction without changing any data register.

All condition codes are unchanged.

Add two cycles without disturbing the preceding comparison.

```asm
    cmpa #10
    nop
    beq .same
    clra
.same:
    rts
```
