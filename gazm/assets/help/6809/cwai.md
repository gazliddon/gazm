---
short: "AND CC with the mask, save a full interrupt frame and wait for an eligible interrupt"
---

## CWAI · 6809

AND CC with the mask, save a full interrupt frame and wait for an eligible interrupt.

Zero mask bits clear the matching CC bits. `E` is set before stacking. Interrupt entry can change the masks.

Clear I to allow IRQ while waiting.

```asm
    cwai #$ef
    rts
```

Requires a valid S stack and an IRQ handler that returns with `rti`.
