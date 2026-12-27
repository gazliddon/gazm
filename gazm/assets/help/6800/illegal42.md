---
short: "The emulator treats `$42` as a 1-byte no-op"
---

## ILLEGAL42 · 6800 (undocumented)

The emulator treats `$42` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $42    ; ILLEGAL42 as data
```

Undocumented hardware behaviour can vary.
