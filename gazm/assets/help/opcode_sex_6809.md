---
short: "Sign-extend B into D"
---

## SEX · 6809

Sign-extend B into D. A becomes `$ff` if bit 7 of B is set and `$00` otherwise.

```asm
    sex
```
