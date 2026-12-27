---
short: "Save registers on S"
---

## PSHS · 6809

Save registers on S. Hardware fixes the order. The list may include the other stack pointer.

All condition codes are unchanged.

Save A and X around a store.

```asm
    pshs a,x
    sta ,x+
    puls a,x
    rts
```

Each byte transferred adds one cycle.
