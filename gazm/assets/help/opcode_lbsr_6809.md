---
short: "Save the return address on the stack and branch to the subroutine"
---

## LBSR · 6809

Save the return address on the stack and branch to the subroutine. Return with `rts`. The 16-bit signed displacement is relative to the next instruction.

```asm
    lbsr target
```
