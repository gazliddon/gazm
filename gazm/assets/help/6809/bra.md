---
short: "Branch unconditionally"
---

## BRA · 6809

Branch unconditionally. The signed 8-bit offset is relative to the next instruction.

All condition codes are unchanged.

Skip the fallback value after a successful check.

```asm
    tsta
    beq .empty
    lda #1
    bra .done
.empty:
    clra
.done:
    rts
```
