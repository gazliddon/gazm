---
short: "The emulator treats `$1f` as a 1-byte no-op"
---

## ILLEGAL1F · 6800 (undocumented)

The emulator treats `$1f` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $1f    ; ILLEGAL1F as data
```

Undocumented hardware behaviour can vary.
