---
short: "Set the carry flag"
---

## SEC · 6800

Set the carry flag.

`C` becomes 1. Other flags are unchanged.

Rotate A left with a one entering bit 0.

```asm
    sec
    rola
    rts
```
