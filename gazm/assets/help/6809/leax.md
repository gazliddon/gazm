---
short: "Put the effective address in X"
---

## LEAX · 6809

Put the effective address in X. A plain indexed operand does not read the data at that address.

Only `Z` changes. It is set if the new address is zero.

Advance X by a signed byte offset in B.

```asm
    ldb #$fe
    leax b,x    ; X moves back two bytes
    rts
```
