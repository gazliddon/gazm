---
short: "Copy the condition code register into A"
---

## TPA · 6800

Copy the condition code register into A.

All condition codes are unchanged.

Read the carry flag as a byte containing 0 or 1.

```asm
    tpa
    anda #1
    rts
```

The AND instruction changes flags after TPA has read them.
