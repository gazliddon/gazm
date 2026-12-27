---
short: "The emulator treats `$55` as a 1-byte no-op"
---

## ILLEGAL55 · 6800 (undocumented)

The emulator treats `$55` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $55    ; ILLEGAL55 as data
```

Undocumented hardware behaviour can vary.
