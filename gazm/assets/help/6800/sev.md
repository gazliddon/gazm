---
short: "Set the overflow flag"
---

## SEV · 6800

Set the overflow flag.

`V` becomes 1. Other flags are unchanged.

Return with V set to signal failure to a caller using BVS.

```asm
    sev
    rts
```
