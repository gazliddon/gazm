---
short: "AND the condition codes with the immediate mask"
---

## ANDCC · 6809

AND the condition codes with the immediate mask. Each zero clears the corresponding flag. `andcc #$ef` clears I.

```asm
    andcc #$ef
```
