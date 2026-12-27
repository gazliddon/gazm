---
short: "The emulator treats `$12` as a 1-byte no-op"
---

## ILLEGAL12 · 6800 (undocumented)

The emulator treats `$12` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $12    ; ILLEGAL12 as data
```

Undocumented hardware behaviour can vary.
