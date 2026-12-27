---
short: "Branch to a nearby routine after pushing the two-byte return address"
---

## BSR · 6800

Branch to a nearby routine after pushing the two-byte return address.

All condition codes are unchanged.

Use a relative call to add the two accumulators.

```asm
    ldaa #4
    ldab #7
    bsr .sum
    rts
.sum:
    aba
    rts
```

The displacement must fit in −128 through +127 bytes from the next instruction.
