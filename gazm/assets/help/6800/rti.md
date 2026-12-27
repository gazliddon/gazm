---
short: "Return from an interrupt using its saved stack frame"
---

## RTI · 6800

Return from an interrupt using its saved stack frame.

Restores all six condition codes along with B, A, X and PC.

Count a device event with a byte in RAM.

```asm
    ldaa $2000
    inca
    staa $2000
    rti
```

Acknowledge the interrupt source as required by the board. Use `rts` for normal calls.
