---
short: "Compare A with B by setting flags for A minus B"
---

## CBA · 6800

Compare A with B by setting flags for A minus B. Both inputs are preserved.

`N` copies the sign bit. `Z` is set for zero. `V` marks signed overflow. `C` marks a borrow.

Return the larger unsigned byte in A.

```asm
    cba
    bcc .done
    tba
.done:
    rts
```
