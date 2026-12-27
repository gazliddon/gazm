---
short: "Continue at the following instruction without taking the branch"
---

## LBRN · 6809

Continue at the following instruction without taking the branch. The signed 16-bit offset is relative to the next instruction.

All condition codes are unchanged.

Leave a disabled path that can be enabled by changing the branch mnemonic.

```asm
    lbrn .clear
    rts
.clear:
    clra
    rts
```
