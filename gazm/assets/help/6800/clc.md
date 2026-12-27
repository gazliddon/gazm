---
short: "Clear the carry flag"
---

## CLC · 6800

Clear the carry flag.

`C` becomes 0. Other flags are unchanged.

Rotate A right with a zero entering bit 7.

```asm
    clc
    rora
    rts
```
