---
short: "Put the effective address in U"
---

## LEAU · 6809

Put the effective address in U. A plain indexed operand does not read the data at that address.

All condition codes are unchanged.

Advance the user stack past a word.

```asm
    ldd ,u
    leau 2,u
    rts
```
