---
short: "Add the operand and incoming carry to A"
---

## ADCA · 6809

Add the operand and incoming carry to A.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks unsigned carry. `H` records carry from bit 3 into bit 4.

Increment a two-byte counter with A as the high byte and B as the low byte.

```asm
    addb #1
    adca #0    ; Apply the carry
    rts
```

`Z` describes only the high byte after this sequence.
