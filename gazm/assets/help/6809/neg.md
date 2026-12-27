---
short: "Replace the addressed byte with its two\u2019s complement"
---

## NEG · 6809

Replace the addressed byte with its two’s complement.

`N` copies the sign bit. `Z` is set for zero. `V` is set for `$80` only. `C` is set for any nonzero input. `H` is undefined.

Take the absolute value of a signed byte.

```asm
    tst ,x
    bpl .done
    neg ,x
.done:
    rts
```

The magnitude of −128 does not fit in a signed byte. The result stays `$80`.
