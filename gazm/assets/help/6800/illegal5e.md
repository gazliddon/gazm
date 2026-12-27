---
short: "The emulator treats `$5e` as a 1-byte no-op"
---

## ILLEGAL5E · 6800 (undocumented)

The emulator treats `$5e` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $5e    ; ILLEGAL5E as data
```

Undocumented hardware behaviour can vary.
