---
short: "Advance to the next instruction without changing any data register"
---

## NOP · 6800

Advance to the next instruction without changing any data register.

All condition codes are unchanged.

Insert a two-cycle delay between two writes.

```asm
    staa $2000
    nop
    stab $2000
    rts
```
