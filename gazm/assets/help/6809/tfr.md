---
short: "Copy the first register to the second"
---

## TFR · 6809

Copy the first register to the second. The source stays intact. Use equal widths. A, B, CC and DP are bytes. D, X, Y, U, S and PC are words.

Flags change only when CC is the destination. Writing PC redirects execution.

Keep a copy of X while advancing through a word.

```asm
    tfr x,y
    ldd ,x++    ; Y still points to the word
    rts
```
