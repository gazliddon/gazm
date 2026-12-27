---
short: "Subtract the byte operand from A"
---

## SUBA · 6800

Subtract the byte operand from A.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` indicates a borrow.

Reduce the byte at X by three.

```asm
    ldaa 0,x
    suba #3
    staa 0,x
    rts
```
