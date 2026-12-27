---
short: "Save registers on U"
---

## PSHU · 6809

Save registers on U. Hardware fixes the order. The list may include the other stack pointer.

All condition codes are unchanged.

Save A and X around a store.

```asm
    pshu a,x
    sta ,x+
    pulu a,x
    rts
```

Initialise U to writable stack space first.
