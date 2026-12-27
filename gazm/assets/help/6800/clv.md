---
short: "Clear the overflow flag"
---

## CLV · 6800

Clear the overflow flag.

`V` becomes 0. Other flags are unchanged.

Return with V clear to signal success to a caller using BVC.

```asm
    clv
    rts
```
