---
short: "Set the IRQ mask flag"
---

## SEI · 6800

Set the IRQ mask flag.

`I` becomes 1. Other flags are unchanged.

Mask IRQ before updating shared data. Restore the saved flags afterwards.

```asm
    tpa
    sei
    inc $2000
    tap
    rts
```
