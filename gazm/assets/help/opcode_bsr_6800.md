---
short: "Save the return address on the stack and branch to the subroutine"
---

## BSR · 6800

Save the return address on the stack and branch to the subroutine. Return with `rts`. The 8-bit signed displacement is relative to the next instruction.

```asm
    bsr target
```
