---
short: "Decrement accumulator B and update N, Z and V"
---

## DECB · 6800

Subtract one from B. DECB updates N, Z and V and preserves carry.

- `N` is set if bit 7 of the result is 1.
- `Z` is set if the result is zero.
- `V` is set only when `$80` becomes `$7F` (signed overflow).

Clear eight bytes starting at X. `BNE` tests the Z flag set by `DECB`.

```asm
clear_eight:
    ldab #8
.loop:
    clr 0,x
    inx
    decb
    bne .loop    ; Repeat while B is nonzero
    rts
```

If B starts at `$00`, it wraps to `$FF` and the loop runs 256 times.
