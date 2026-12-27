---
short: "Replace B with its two\u2019s complement"
---

## NEGB · 6809

Replace B with its two’s complement.

`N` copies the sign bit. `Z` is set for zero. `V` is set for `$80` only. `C` is set for any nonzero input. `H` is undefined.

Take the absolute value of a signed byte.

```asm
    tstb
    bpl .done
    negb
.done:
    rts
```

The magnitude of −128 does not fit in a signed byte. The result stays `$80`.
