---
short: "Replace the addressed byte with its two\u2019s complement"
---

## NEG · 6800

Replace the addressed byte with its two’s complement.

`N` copies the sign bit. `Z` is set for zero. `V` is set for `$80` only. `C` is set for any nonzero input.

Take the absolute value of a signed byte.

```asm
    tst 0,x
    bpl .done
    neg 0,x
.done:
    rts
```

The magnitude of −128 does not fit in a signed byte. The result stays `$80`.
