---
short: "Subtract the byte operand from B"
---

## SUBB · 6800

Subtract the byte operand from B.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` indicates a borrow.

Reduce the byte at X by three.

```asm
    ldab 0,x
    subb #3
    stab 0,x
    rts
```
