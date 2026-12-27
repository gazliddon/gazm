---
short: "Add one to B"
---

## INCB · 6809

Add one to B.

`N` copies the sign bit. `Z` is set for zero. `V` is set only for `$7F` → `$80`. Carry is preserved.

Return the index of the first zero byte at X, up to 255.

```asm
    clrb
.scan:
    tst ,x+
    beq .found
    incb
    bne .scan
.found:
    rts
```

A full 256-byte scan with no match wraps the index to zero.
