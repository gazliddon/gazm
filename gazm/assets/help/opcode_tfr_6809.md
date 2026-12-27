---
short: "Copy the first register into the second"
---

## TFR · 6809

Copy the first register into the second. `tfr a,b` copies A to B and leaves A unchanged. Writing PC changes control flow. Flags change only when CC is the destination.

Use registers of the same width. The 8-bit registers are A, B, CC and DP. The 16-bit registers are D, X, Y, U, S and PC. Use `exg` to swap values.

```asm
    tfr x,y
```
