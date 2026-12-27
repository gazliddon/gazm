---
short: "Copy B to A and keep the original byte"
---

## TBA · 6800

Copy B to A and keep the original byte.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Extract the low nibble without losing the input.

```asm
    tba
    anda #$0f
    rts
```
