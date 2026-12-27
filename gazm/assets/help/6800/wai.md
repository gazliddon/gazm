---
short: "Stack the CPU state and wait for an eligible interrupt"
---

## WAI · 6800

Stack the CPU state and wait for an eligible interrupt. The handler can return with `rti`.

The saved flags retain their pre-wait values. Interrupt entry sets `I`.

Enable IRQ before waiting for the next device event.

```asm
    cli
    wai
    rts
```

Initialise SP and install the handler before waiting.
