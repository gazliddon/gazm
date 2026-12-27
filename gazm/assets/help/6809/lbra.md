---
short: "Branch unconditionally"
---

## LBRA · 6809

Branch unconditionally. The signed 16-bit offset is relative to the next instruction.

All condition codes are unchanged.

Skip the fallback value after a successful check.

```asm
    tsta
    beq .empty
    lda #1
    lbra .done
.empty:
    clra
.done:
    rts
```
