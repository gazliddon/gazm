---
short: "The emulator treats `$4e` as a 1-byte no-op"
---

## ILLEGAL4E · 6800 (undocumented)

The emulator treats `$4e` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $4e    ; ILLEGAL4E as data
```

Undocumented hardware behaviour can vary.
