---
short: "The emulator treats `$4b` as a 1-byte no-op"
---

## ILLEGAL4B · 6800 (undocumented)

The emulator treats `$4b` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $4b    ; ILLEGAL4B as data
```

Undocumented hardware behaviour can vary.
