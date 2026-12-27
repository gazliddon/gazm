---
short: "Replace A with its two\u2019s complement"
---

## NEGA · 6800

Replace A with its two’s complement.

`N` copies the sign bit. `Z` is set for zero. `V` is set for `$80` only. `C` is set for any nonzero input.

Reverse a signed velocity.

```asm
    ldaa #5
    nega    ; A = $FB (-5)
    rts
```

The magnitude of −128 does not fit in a signed byte. The result stays `$80`.
