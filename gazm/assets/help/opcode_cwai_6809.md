---
short: "Mask the condition codes and wait for an interrupt"
---

## CWAI · 6809

The processor ANDs CC with an immediate mask, stacks the machine state and waits for an eligible interrupt. A mask of `$ff` preserves the interrupt masks.

```asm
    cwai #$ff
```
