---
short: "Copy the low six bits of A into the condition code register"
---

## TAP · 6800

Copy the low six bits of A into the condition code register.

Bits 5 through 0 replace `H I N Z V C` respectively.

Restore the saved interrupt mask and arithmetic flags.

```asm
    tpa
    psha
    sei
    inc $2000
    pula
    tap
    rts
```
