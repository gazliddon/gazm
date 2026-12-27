---
short: "Save the machine state and enter the software interrupt handler through `$fffa`"
---

## SWI · 6809

Save the machine state and enter the software interrupt handler through `$fffa`. Return with `rti`.

Sets `E` before stacking the full state. Then sets `I` and `F` to mask IRQ and FIRQ.

Pass a service number in A to a handler that accepts it.

```asm
    lda #1
    swi
    rts
```

Requires a valid stack and an installed handler.
