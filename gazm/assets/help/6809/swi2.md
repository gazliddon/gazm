---
short: "Save the machine state and enter the software interrupt handler through `$fff4`"
---

## SWI2 · 6809

Save the machine state and enter the software interrupt handler through `$fff4`. Return with `rti`.

Sets `E` before stacking the full state. The interrupt masks stay unchanged.

Pass a service number in A to a handler that accepts it.

```asm
    lda #1
    swi2
    rts
```

Requires a valid stack and an installed handler.
