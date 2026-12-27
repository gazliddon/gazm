---
short: "Test selected bits of A without changing A"
---

## BITA · 6809

Test selected bits of A without changing A.

`N` copies bit 7 of the AND result. `Z` is set when no selected bit is set. `V` clears. Carry is preserved.

Clear A if bit 2 is set.

```asm
    bita #$04
    beq .done
    clra
.done:
    rts
```
