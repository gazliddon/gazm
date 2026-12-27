---
short: "Shift the addressed byte left one bit"
---

## LSL · 6809

Shift the addressed byte left one bit. Bit 7 moves into carry and bit 0 becomes zero. Equivalent to `asl`.

```asm
    lsl $1234
```
