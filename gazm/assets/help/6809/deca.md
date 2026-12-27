---
short: "Subtract one from A"
---

## DECA · 6809

Subtract one from A.

`N` copies the sign bit. `Z` is set for zero. `V` is set only for `$80` → `$7F`. Carry is preserved.

Clear eight bytes starting at X.

```asm
    lda #8
.loop:
    clr ,x+
    deca
    bne .loop
    rts
```

An initial count of zero gives 256 iterations.
