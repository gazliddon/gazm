---
short: "Restore registers from S"
---

## PULS · 6809

Restore registers from S. Hardware fixes the order. The list may include the other stack pointer.

Pulling CC replaces all flags from the stack. Otherwise flags are unchanged.

Restore A and X after using them as scratch registers.

```asm
    pshs a,x
    lda ,x+
    puls a,x
    rts
```

Each byte transferred adds one cycle.
