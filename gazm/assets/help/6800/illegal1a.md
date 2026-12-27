---
short: "The emulator treats `$1a` as a 1-byte no-op"
---

## ILLEGAL1A · 6800 (undocumented)

The emulator treats `$1a` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $1a    ; ILLEGAL1A as data
```

Undocumented hardware behaviour can vary.
