---
short: "Swap the two registers"
---

## EXG · 6809

Swap the two registers. Use equal widths. A, B, CC and DP are bytes. D, X, Y, U, S and PC are words.

Flags are replaced if either operand is CC. Writing PC redirects execution.

Reverse the byte order in D.

```asm
    ldd #$1234
    exg a,b    ; D = $3412
    rts
```
