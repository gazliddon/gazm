---
short: "The emulator treats `$13` as a 1-byte no-op"
---

## ILLEGAL13 · 6800 (undocumented)

The emulator treats `$13` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $13    ; ILLEGAL13 as data
```

Undocumented hardware behaviour can vary.
