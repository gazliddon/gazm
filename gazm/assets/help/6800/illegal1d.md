---
short: "The emulator treats `$1d` as a 1-byte no-op"
---

## ILLEGAL1D · 6800 (undocumented)

The emulator treats `$1d` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $1d    ; ILLEGAL1D as data
```

Undocumented hardware behaviour can vary.
