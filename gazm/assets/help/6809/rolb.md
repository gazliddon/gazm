---
short: "Rotate B left one bit"
---

## ROLB · 6809

Rotate B left one bit. The old carry enters bit 0.

`N` copies the sign bit. `Z` is set for zero. `C` receives old bit 7. `V` is the new N XOR C.

Shift a known one into the low bit.

```asm
    clrb
    orcc #$01
    rolb    ; B = $01
    rts
```
