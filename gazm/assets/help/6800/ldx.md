---
short: "Load X from the operand"
---

## LDX · 6800

Load X from the operand. The high byte occupies the lower address.

`N` follows the top bit of the transferred value. `Z` tests for zero. `V` clears. Carry is unchanged.

Point X at a table and load its second byte.

```asm
    ldx #$2000
    ldaa 1,x
    rts
```
