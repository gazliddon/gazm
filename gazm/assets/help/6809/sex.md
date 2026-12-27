---
short: "Sign-extend B into D"
---

## SEX · 6809

Sign-extend B into D. A becomes `$FF` for negative B and zero otherwise.

`N` copies bit 15 of D. `Z` is set for zero. `V` and `C` are unchanged.

Apply a signed byte adjustment to a word.

```asm
    ldb #$fc
    sex    ; D = -4
    addd #100    ; D = 96
    rts
```
