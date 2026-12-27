---
short: "Subtract the operand and incoming borrow from B"
---

## SBCB · 6809

Subtract the operand and incoming borrow from B.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow. `H` is undefined.

Decrement a two-byte counter with B as the high byte and A as the low byte.

```asm
    suba #1
    sbcb #0    ; Apply the borrow
    rts
```

`Z` describes only the high byte after this sequence.
