---
short: "Subtract the operand and incoming borrow from A"
---

## SBCA · 6809

Subtract the operand and incoming borrow from A.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow. `H` is undefined.

Decrement a two-byte counter with A as the high byte and B as the low byte.

```asm
    subb #1
    sbca #0    ; Apply the borrow
    rts
```

`Z` describes only the high byte after this sequence.
