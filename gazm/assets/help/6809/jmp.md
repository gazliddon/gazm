---
short: "Jump to the effective address without saving a return address"
---

## JMP · 6809

Jump to the effective address without saving a return address.

All condition codes are unchanged.

Tail-call a helper so its RTS returns to the original caller.

```asm
    jmp .twice
.twice:
    asla
    rts
```
