---
short: "Clear the condition code bits selected by zeroes in the mask"
---

## ANDCC · 6809

Clear the condition code bits selected by zeroes in the mask.

Bits 7 through 0 are `E F H I N Z V C`. Other bits keep their values.

Enable IRQ, leaving the FIRQ mask alone.

```asm
    andcc #$ef
    rts
```

Install a valid IRQ handler before clearing I.
