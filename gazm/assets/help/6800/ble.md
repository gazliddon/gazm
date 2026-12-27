---
short: "Take a short branch when Z = 1 or N \u2260 V"
---

## BLE · 6800

Take a short branch when `Z = 1 or N ≠ V`. The signed byte offset starts at the next instruction.

The branch leaves all flags unchanged.

Advance X if signed A ≤ B.

```asm
    cba
    ble .advance
    rts
.advance:
    inx
    rts
```
