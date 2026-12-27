---
short: "Clear the IRQ mask flag"
---

## CLI · 6800

Clear the IRQ mask flag.

`I` becomes 0. Other flags are unchanged.

Enable IRQ after setting up the stack and IRQ vector.

```asm
    cli
    nop
    rts
```
