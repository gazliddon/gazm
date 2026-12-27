---
short: "Pause until an interrupt request arrives"
---

## SYNC · 6809

Pause until an interrupt request arrives. A masked request resumes execution without entering the handler.

All condition codes are unchanged.

Wait for an event, then check a flag set by the handler.

```asm
.wait:
    sync
    tst $2000
    beq .wait
    rts
```

The flag is checked after waking. An event source must be active.
