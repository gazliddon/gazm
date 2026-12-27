---
short: "Jump to the effective address without saving a return address"
---

## JMP · 6800

Jump to the effective address without saving a return address.

All condition codes are unchanged.

Dispatch through X to a routine supplied by the caller.

```asm
    jmp 0,x
```
