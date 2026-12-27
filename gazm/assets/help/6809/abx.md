---
short: "Add unsigned B to X"
---

## ABX · 6809

Add unsigned B to X. The sum wraps at 16 bits.

All condition codes are unchanged.

Read byte 200 of a table starting at X.

```asm
    ldb #200
    abx
    lda ,x
    rts
```

The offset in `lda b,x` would be signed.
