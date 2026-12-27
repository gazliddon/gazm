---
short: "Test bits common to A and the mask, leaving A intact"
---

## BITA · 6800

Test bits common to A and the mask, leaving A intact.

`N` follows bit 7 of the masked value. `Z` sets if the intersection is empty. `V` clears and `C` stays unchanged.

Advance X if either of the low two bits is set.

```asm
    bita #3
    beq .done
    inx
.done:
    rts
```
