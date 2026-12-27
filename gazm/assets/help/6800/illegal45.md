---
short: "The emulator treats `$45` as a 1-byte no-op"
---

## ILLEGAL45 · 6800 (undocumented)

The emulator treats `$45` as a 1-byte no-op.

In the emulator model, all condition codes are unchanged.

Preserve this encoding in a byte dump. Use `nop` for portable padding.

```asm
    fcb $45    ; ILLEGAL45 as data
```

Undocumented hardware behaviour can vary.
