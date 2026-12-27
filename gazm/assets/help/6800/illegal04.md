---
short: "The emulator treats `$04` as a 1-byte no-op"
---

## ILLEGAL04 · 6800 (undocumented)

The emulator treats `$04` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $04    ; ILLEGAL04 as data
```

Undocumented hardware behaviour can vary.
