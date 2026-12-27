---
short: "Subtract the byte operand and borrow from A"
---

## SBCA · 6800

Subtract the byte operand and borrow from A.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` indicates a borrow.

Subtract a word at X with A holding the high byte.

```asm
    subb 1,x
    sbca 0,x
    rts
```
