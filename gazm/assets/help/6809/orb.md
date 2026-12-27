---
short: "Set each bit selected by the mask in B"
---

## ORB · 6809

Set each bit selected by the mask in B.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Set bit 1.

```asm
    ldb #$a5
    orb #$02    ; B = $a7
    rts
```
