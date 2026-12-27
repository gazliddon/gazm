---
short: "Return from an interrupt using its saved stack frame"
---

## RTI · 6809

Return from an interrupt using its saved stack frame.

Restores CC first. A saved `E = 1` restores the full frame. With `E = 0` only PC follows CC.

Record a tick in an interrupt handler.

```asm
    inc $2000
    rti
```

Acknowledge the interrupt source as required by the board. Use `rts` for normal calls.
