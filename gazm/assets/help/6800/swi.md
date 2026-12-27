---
short: "Save the machine state and enter the software interrupt handler through `$fffa`"
---

## SWI · 6800

Save the machine state and enter the software interrupt handler through `$fffa`. Return with `rti`.

Sets `I` after saving the previous flags on the stack.

Pass a service ID in B to the installed monitor.

```asm
    ldab #3
    swi
    rts
```

Requires a valid stack and an installed handler.
