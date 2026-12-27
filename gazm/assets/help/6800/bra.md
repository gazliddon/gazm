---
short: "Add a signed byte offset to the address of the next instruction"
---

## BRA · 6800

Add a signed byte offset to the address of the next instruction.

All condition codes are unchanged.

Keep an idle loop running while waiting for interrupts.

```asm
.idle:
    bra .idle
```
