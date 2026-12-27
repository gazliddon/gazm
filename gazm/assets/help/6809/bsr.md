---
short: "Push the return address and branch to a subroutine"
---

## BSR · 6809

Push the return address and branch to a subroutine. The signed 8-bit offset is relative to the next instruction.

All condition codes are unchanged.

Call a helper that doubles A.

```asm
    bsr .double
    rts
.double:
    asla
    rts
```
