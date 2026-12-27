---
short: "Put the effective address in S"
---

## LEAS · 6809

Put the effective address in S. A plain indexed operand does not read the data at that address.

All condition codes are unchanged.

Reserve two local bytes and release them before returning.

```asm
    leas -2,s
    std ,s
    leas 2,s
    rts
```
