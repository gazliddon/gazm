---
short: "Continue at the following instruction without taking the branch"
---

## BRN · 6809

Continue at the following instruction without taking the branch. The signed 8-bit offset is relative to the next instruction.

All condition codes are unchanged.

Leave a disabled path that can be enabled by changing the branch mnemonic.

```asm
    brn .clear
    rts
.clear:
    clra
    rts
```
