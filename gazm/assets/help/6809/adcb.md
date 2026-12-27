---
short: "Add the operand and incoming carry to B"
---

## ADCB · 6809

Add the operand and incoming carry to B.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks unsigned carry. `H` records carry from bit 3 into bit 4.

Increment a two-byte counter with B as the high byte and A as the low byte.

```asm
    adda #1
    adcb #0    ; Apply the carry
    rts
```

`Z` describes only the high byte after this sequence.
