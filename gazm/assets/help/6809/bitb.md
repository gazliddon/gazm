---
short: "Test selected bits of B without changing B"
---

## BITB · 6809

Test selected bits of B without changing B.

`N` copies bit 7 of the AND result. `Z` is set when no selected bit is set. `V` clears. Carry is preserved.

Clear B if bit 2 is set.

```asm
    bitb #$04
    beq .done
    clrb
.done:
    rts
```
