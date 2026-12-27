---
short: "Rotate A right one bit"
---

## RORA · 6809

Rotate A right one bit. The old carry enters bit 7.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 0. `V` is preserved.

Shift a known one into the high bit.

```asm
    clra
    orcc #$01
    rora    ; A = $80
    rts
```
