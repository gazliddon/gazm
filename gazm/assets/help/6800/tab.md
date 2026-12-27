---
short: "Copy A to B and keep the original byte"
---

## TAB · 6800

Copy A to B and keep the original byte.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Extract the low nibble without losing the input.

```asm
    tab
    andb #$0f
    rts
```
