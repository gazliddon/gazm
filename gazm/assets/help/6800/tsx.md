---
short: "Set X to SP plus one, the address of the top byte"
---

## TSX · 6800

Set X to SP plus one, the address of the top byte.

All condition codes are unchanged.

Peek at saved A without removing it from the stack.

```asm
    psha
    tsx
    ldab 0,x
    pula
    rts
```
