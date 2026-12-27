---
short: "Set SP to X minus one"
---

## TXS · 6800

Set SP to X minus one. The next pull reads at X.

All condition codes are unchanged.

Set the initial stack just below `$4000`.

```asm
    ldx #$4000
    txs
    psha    ; Writes $3FFF
    pula
```
