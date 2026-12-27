---
short: "Increment SP by one to discard a byte"
---

## INS · 6800

Increment SP by one to discard a byte.

All condition codes are unchanged.

Save A temporarily, then discard its old value.

```asm
    psha
    clra
    ins
    rts
```
