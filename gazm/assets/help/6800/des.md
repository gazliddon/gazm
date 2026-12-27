---
short: "Decrement SP to reserve one byte"
---

## DES · 6800

Decrement SP to reserve one byte.

All condition codes are unchanged.

Use one local byte via X, then free it.

```asm
    des
    tsx
    staa 0,x
    ins
    rts
```
