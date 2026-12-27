---
short: "Restore registers from U"
---

## PULU · 6809

Restore registers from U. Hardware fixes the order. The list may include the other stack pointer.

Pulling CC replaces all flags from the stack. Otherwise flags are unchanged.

Restore A and X after using them as scratch registers.

```asm
    pshu a,x
    lda ,x+
    pulu a,x
    rts
```

Initialise U to writable stack space first.
