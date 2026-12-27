---
short: "Set each bit selected by the mask in A"
---

## ORA · 6809

Set each bit selected by the mask in A.

`N` copies the sign bit. `Z` is set for zero. `V` clears. Carry is preserved.

Set bit 1.

```asm
    lda #$a5
    ora #$02    ; A = $a7
    rts
```
