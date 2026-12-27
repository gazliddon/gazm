---
short: "Subtract B from A"
---

## SBA · 6800

Subtract B from A. B is preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Find the space remaining in a buffer.

```asm
    ldaa #32
    ldab #12
    sba    ; A = 20
    rts
```
