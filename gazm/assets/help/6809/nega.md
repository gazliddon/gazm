---
short: "Replace A with its two\u2019s complement"
---

## NEGA · 6809

Replace A with its two’s complement.

`N` copies the sign bit. `Z` is set for zero. `V` is set for `$80` only. `C` is set for any nonzero input. `H` is undefined.

Take the absolute value of a signed byte.

```asm
    tsta
    bpl .done
    nega
.done:
    rts
```

The magnitude of −128 does not fit in a signed byte. The result stays `$80`.
