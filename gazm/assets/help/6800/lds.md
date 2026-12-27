---
short: "Load SP from the operand"
---

## LDS · 6800

Load SP from the operand. The high byte occupies the lower address.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Set the stack below `$4000` at startup.

```asm
    lds #$3fff
    psha    ; Writes $3FFF
    pula
```
