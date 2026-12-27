---
short: "Set the condition code bits selected by ones in the mask"
---

## ORCC · 6809

Set the condition code bits selected by ones in the mask.

Bits 7 through 0 are `E F H I N Z V C`. Other bits keep their values.

Mask IRQ and FIRQ during a critical section, then restore CC.

```asm
    pshs cc
    orcc #$50
    inc $2000
    puls cc
    rts
```
