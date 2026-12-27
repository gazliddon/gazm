---
short: "Push the return address and branch to a subroutine"
---

## LBSR · 6809

Push the return address and branch to a subroutine. The signed 16-bit offset is relative to the next instruction.

All condition codes are unchanged.

Call a helper that doubles A.

```asm
    lbsr .double
    rts
.double:
    asla
    rts
```
