---
short: "Subtract the byte operand and borrow from B"
---

## SBCB · 6800

Subtract the byte operand and borrow from B.

`N` follows bit 7. `Z` marks zero. `V` signals signed overflow. `C` indicates a borrow.

Subtract a word at X with B holding the high byte.

```asm
    suba 1,x
    sbcb 0,x
    rts
```
