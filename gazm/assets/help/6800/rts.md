---
short: "Pull the saved return address into PC"
---

## RTS · 6800

Pull the saved return address into PC. Balance all pushes first.

All condition codes are unchanged.

Restore B before returning to the caller.

```asm
    pshb
    ldab 0,x
    addb #1
    stab 0,x
    pulb
    rts
```
